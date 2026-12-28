//! Fewer stops for a console wave of 64 lanes run as two host waves of 32 (`LARP_SWAP_STOPS`).
//!
//! NVIDIA's waves hold 32 lanes. Where a console program asks its whole wave something (a
//! ballot, a sum, the first lane's value, a branch the wave takes together), the two halves
//! swap their parts through group memory:
//!
//! ```text
//! store mine ; stop ; read both ; stop
//! ```
//!
//! The first stop makes the other half's part visible. The second only keeps the next swap from
//! overwriting the dwords while a slower half still reads them. Every stop makes the whole
//! thread group wait, and a light loop makes two of them for each turn.
//!
//! The lowering writes every swap in that plain form and notes it down ([`Swap`]). This pass
//! then works on the finished program, where all the ways through it are known:
//!
//! 1. **Shared stops** ([`Module::share_stops`]). Two swaps of one block, the second not made
//!    from what the first gave, store together, stop once and read together.
//! 2. **Slots of their own** ([`Module::settle_swaps`]). A second stop is left out where every
//!    way from it to a store into the same dwords passes another stop. Swaps that follow each
//!    other get different dwords so that this holds.
//! 3. **Turns** ([`Module::turn_about`]). A swap a loop makes once per turn meets only itself:
//!    it gets two sets of dwords and uses them by turns.
//!
//! # Why this is safe
//!
//! Between the two stops of a swap stand only that swap's own reads. So whatever the program
//! itself reads or writes before the second stop is before the first one too, and whatever is
//! after the second is after the first: leaving the second out unorders no two accesses of the
//! program. That leaves the swap's own dwords. Both halves of a console wave pass the same stops
//! in the same order (a swap stands only where every lane of the wave runs). A half that is
//! past stop `k` knows the other has reached stop `k`, and so has made every read before it. If
//! a stop lies on every way from a swap's reads to the next store into its dwords, no store can
//! come before a read.
//!
//! Moving instructions for (1) keeps the same promise: nothing with an effect is moved, and a
//! read of memory only where no write of the program can come before it.
//!
//! A thread group of several console waves is held to more: its waves may take different ways,
//! and the hardware matches their stops by number. There only a swap that every wave makes
//! exactly once (in no loop, on every way to the end) changes, which takes the same number of
//! stops from all of them.

use std::collections::HashSet;

use super::loops::{Graph, Loop, loops};
use super::opt::Effect;
use super::{Bin, Module, Op, Term, TypeDef, V, for_each_operand, successors};

/// The most values one stop is shared by, and the most pairs of dwords a console wave gets.
const SHARE_MOST: usize = 8;
const SLOTS_MOST: usize = 24;
/// The dwords D3D12 allows a thread group.
const GROUP_DWORDS: u32 = 8192;

/// One swap as the lowering wrote it.
#[derive(Debug, Clone)]
pub(crate) struct Swap {
    /// The first dword of the pair, `add pair, 0`: the pass writes the slot's place in the 0.
    /// `None`: dwords this pass must not move (they are not the exchange pair).
    pub base: Option<u32>,
    /// Swaps of one kind use the same dwords; those of different kinds never do.
    pub kind: u8,
    /// Its own part (several values where they are fetched together).
    pub stores: Vec<u32>,
    pub stop: u32,
    pub reads: Vec<u32>,
    pub second: u32,
}

/// Where the swaps' dwords are.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room {
    /// The console waves of a thread group, each with its own pair.
    pub waves: u32,
    /// From the first dword of the exchange pairs to the first dword that is free.
    pub free: u32,
    /// The group memory declared so far, in dwords.
    pub dwords: u32,
}

/// What [`Module::settle_swaps`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Settled {
    /// Stops in the program for swaps, before and after.
    pub before: u32,
    pub after: u32,
    /// Dwords of group memory to declare.
    pub dwords: u32,
}

/// Swaps that share their stops, as places in the list given.
#[derive(Debug, Clone)]
struct Unit {
    swaps: Vec<usize>,
    stop: u32,
    second: u32,
    block: usize,
    /// The second stop stays.
    kept: bool,
    /// Uses two sets of slots by turns, changing at this loop header.
    turns: Option<usize>,
    /// The first of its slots.
    slot: usize,
}

impl Unit {
    fn width(&self) -> usize {
        self.swaps.len() * if self.turns.is_some() { 2 } else { 1 }
    }
}

/// What matters to a walk between a swap's reads and the next store.
#[derive(Clone, Copy)]
enum Event {
    /// A stop of the program's own, or the first of a swap.
    Stop,
    /// The second stop of this unit.
    Second(usize),
    /// A store of this unit.
    Store(usize),
}

/// The walks' map: per block its events in order, and its successors.
struct Ways {
    events: Vec<Vec<(usize, Event)>>,
    next: Vec<Vec<usize>>,
}

impl Ways {
    /// The units whose store some way reaches from `from` (a block and a place in it) without a
    /// stop, and the blocks entered so. `wall`: a block no way goes into.
    fn reach(&self, units: &[Unit], from: (usize, usize), wall: Option<usize>) -> (HashSet<usize>, HashSet<(usize, usize)>) {
        let (mut stores, mut edges) = (HashSet::new(), HashSet::new());
        let mut entered = HashSet::new();
        let mut work = vec![(from.0, Some(from.1))];
        while let Some((b, after)) = work.pop() {
            let mut stopped = false;
            for &(at, event) in &self.events[b] {
                if after.is_some_and(|a| at <= a) {
                    continue;
                }
                match event {
                    Event::Stop => stopped = true,
                    Event::Second(u) => stopped = units[u].kept,
                    Event::Store(u) => {
                        stores.insert(u);
                    }
                }
                if stopped {
                    break;
                }
            }
            if stopped {
                continue;
            }
            for &t in &self.next[b] {
                edges.insert((b, t));
                if wall != Some(t) && entered.insert(t) {
                    work.push((t, None));
                }
            }
        }
        (stores, edges)
    }
}

impl Module {
    /// Leaves out the stops of `swaps` that nothing needs. `lds`: the group memory's global.
    /// Run on the finished program, before the clean-up passes.
    pub(crate) fn settle_swaps(&mut self, swaps: &[Swap], lds: V, room: Room) -> Settled {
        let before = 2 * swaps.len() as u32;
        let mut done = Settled { before, after: before, dwords: room.dwords };
        if swaps.is_empty() || self.blocks.is_empty() {
            return done;
        }
        let g = Graph::of(self);
        let place = self.places();
        let mut units: Vec<Unit> = Vec::new();
        for (k, s) in swaps.iter().enumerate() {
            let Some((block, _)) = place[s.stop as usize] else { return done };
            units.push(Unit {
                swaps: vec![k],
                stop: s.stop,
                second: s.second,
                block,
                kept: !g.reached(block) || room.waves > 1 && !self.made_once(&g, block),
                turns: None,
                slot: 0,
            });
        }
        let effects = self.effects();
        self.share_stops(swaps, &mut units, &effects, slots_for(room).min(SHARE_MOST));

        let ways = self.ways(swaps, &units);
        let all = loops(&g);
        // The second stops that stay: a swap that comes round to itself. Each one that stays is
        // a stop for the others, so the walks are made again until nothing changes.
        let place = self.places();
        let mut reach: Vec<HashSet<usize>>;
        loop {
            let mut again = false;
            reach = vec![HashSet::new(); units.len()];
            for u in 0..units.len() {
                if units[u].kept {
                    continue;
                }
                let from = place[units[u].second as usize].expect("placed");
                let (stores, _) = ways.reach(&units, from, None);
                let movable = units[u].swaps.iter().all(|&k| swaps[k].base.is_some());
                if stores.contains(&u) {
                    if units[u].turns.is_none() && movable && room.waves == 1 {
                        // (the loop's join must be there where the addresses are made)
                        let inside = |h: usize| {
                            units[u].swaps.iter().filter_map(|&k| swaps[k].base).all(|b| {
                                place[b as usize].is_some_and(|(at, _)| g.dominates(h, at))
                            })
                        };
                        units[u].turns = turn_header(&ways, &units, u, from, &g, &all).filter(|&h| inside(h));
                    }
                    if units[u].turns.is_none() {
                        units[u].kept = true;
                        again = true;
                    }
                }
                // dwords that cannot be moved: another swap of the kind is as good as itself
                if !movable
                    && !units[u].kept
                    && stores.iter().any(|&v| self.same_kind(swaps, &units[u], &units[v]))
                {
                    units[u].kept = true;
                    again = true;
                }
                reach[u] = stores;
            }
            if !again {
                // Slots for all of them; one that finds none keeps its stop.
                if give_slots(swaps, &mut units, &reach, room) {
                    break;
                }
            }
        }

        let mut most = 0;
        for unit in &units {
            for (k, &s) in unit.swaps.iter().enumerate() {
                let Some(base) = swaps[s].base else { continue };
                let first = unit.slot + k;
                let last = if unit.turns.is_some() { first + unit.swaps.len() } else { first };
                most = most.max(last);
                let offset = match unit.turns {
                    None => self.i32(place_of(first, room)),
                    Some(h) => self.turn_about(&g, h, place_of(first, room), place_of(last, room)),
                };
                let Op::Bin(Bin::Add, _, k) = &mut self.insts[base as usize].op else {
                    unreachable!("a swap's base is an addition")
                };
                *k = offset;
            }
        }
        let gone: HashSet<u32> = units.iter().filter(|u| !u.kept).map(|u| u.second).collect();
        for b in &mut self.blocks {
            b.body.retain(|i| !gone.contains(i));
        }
        done.after = units.iter().map(|u| 1 + u32::from(u.kept)).sum();
        if most > 0 {
            done.dwords = self.widen_group_memory(lds, room.dwords + 2 * room.waves * most as u32);
        }
        done
    }

    /// Per instruction, the block and the place in its body.
    fn places(&self) -> Vec<Option<(usize, usize)>> {
        let mut out = vec![None; self.insts.len()];
        for (b, block) in self.blocks.iter().enumerate() {
            for (k, &i) in block.body.iter().enumerate() {
                out[i as usize] = Some((b, k));
            }
        }
        out
    }

    /// Whether every run of the program passes block `b` exactly once.
    fn made_once(&self, g: &Graph, b: usize) -> bool {
        let ends = |x: usize| matches!(self.blocks[x].term, Some(Term::Ret) | None);
        let mut seen = vec![false; self.blocks.len()];
        // from the entry round `b` to an end: some way misses it
        let mut work = if b == 0 { Vec::new() } else { vec![0] };
        while let Some(x) = work.pop() {
            if x == b || std::mem::replace(&mut seen[x], true) {
                continue;
            }
            if ends(x) {
                return false;
            }
            work.extend(g.succ[x].iter().copied());
        }
        // from `b` back to it: a loop
        let mut seen = vec![false; self.blocks.len()];
        let mut work = g.succ[b].clone();
        while let Some(x) = work.pop() {
            if x == b {
                return false;
            }
            if !std::mem::replace(&mut seen[x], true) {
                work.extend(g.succ[x].iter().copied());
            }
        }
        true
    }

    fn same_kind(&self, swaps: &[Swap], a: &Unit, b: &Unit) -> bool {
        swaps[a.swaps[0]].kind == swaps[b.swaps[0]].kind
    }

    fn is_stop(&self, inst: u32) -> bool {
        self.barrier_mode(inst).is_some_and(|mode| mode & 1 != 0)
    }

    fn ways(&self, swaps: &[Swap], units: &[Unit]) -> Ways {
        let mut own = std::collections::HashMap::new();
        for (u, unit) in units.iter().enumerate() {
            own.insert(unit.second, Event::Second(u));
            for &k in &unit.swaps {
                own.extend(swaps[k].stores.iter().map(|&s| (s, Event::Store(u))));
            }
        }
        let events = self
            .blocks
            .iter()
            .map(|b| {
                b.body
                    .iter()
                    .enumerate()
                    .filter_map(|(k, i)| match own.get(i) {
                        Some(&e) => Some((k, e)),
                        None if self.is_stop(*i) => Some((k, Event::Stop)),
                        None => None,
                    })
                    .collect()
            })
            .collect();
        let next = self.blocks.iter().map(|b| successors(b.term).iter().copied().collect()).collect();
        Ways { events, next }
    }

    /// Whether a write of the program itself (not a swap's) can come before the start of each
    /// block, and per block the place of its first one.
    fn written_before(&self, effects: &[Effect], own: &HashSet<u32>) -> (Vec<bool>, Vec<Option<usize>>) {
        let writes = |i: &u32| {
            !own.contains(i)
                && match &self.insts[*i as usize].op {
                    Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => true,
                    Op::Call(..) => !self.is_stop(*i) && self.class(effects, *i) == Effect::Writes,
                    _ => false,
                }
        };
        let first: Vec<Option<usize>> = self.blocks.iter().map(|b| b.body.iter().position(writes)).collect();
        let mut before = vec![false; self.blocks.len()];
        let mut work: Vec<usize> = (0..self.blocks.len()).filter(|&b| first[b].is_some()).collect();
        while let Some(b) = work.pop() {
            for &t in successors(self.blocks[b].term).iter() {
                if !std::mem::replace(&mut before[t], true) {
                    work.push(t);
                }
            }
        }
        (before, first)
    }

    /// Swaps of one block that need nothing of each other stop once together: the later one's
    /// stop serves both, and what is made from the earlier one's values moves behind it.
    fn share_stops(&mut self, swaps: &[Swap], units: &mut Vec<Unit>, effects: &[Effect], most: usize) {
        let own: HashSet<u32> = swaps
            .iter()
            .flat_map(|s| s.reads.iter().chain(&s.stores).copied().chain([s.stop, s.second]))
            .collect();
        let (before, first_write) = self.written_before(effects, &own);
        let mut out: Vec<Unit> = Vec::new();
        for b in 0..self.blocks.len() {
            let at = |m: &Module, i: u32| m.blocks[b].body.iter().position(|&x| x == i);
            let mut here: Vec<Unit> = units.iter().filter(|u| u.block == b).cloned().collect();
            here.sort_by_key(|u| at(self, u.stop));
            for next in here {
                let joined = match out.last_mut() {
                    Some(last) if last.block == b && last.swaps.len() < most => self.share(swaps, last, &next, effects, |from| {
                        before[b] || first_write[b].is_some_and(|w| w < from)
                    }),
                    _ => false,
                };
                if !joined {
                    out.push(next);
                }
            }
        }
        *units = out;
    }

    /// Makes `next` one with `last`, before it in the same block, if nothing stands against it.
    fn share(
        &mut self,
        swaps: &[Swap],
        last: &mut Unit,
        next: &Unit,
        effects: &[Effect],
        written: impl Fn(usize) -> bool,
    ) -> bool {
        let new = &swaps[next.swaps[0]];
        if last.kept || next.kept || new.base.is_none() || swaps[last.swaps[0]].base.is_none() {
            return false;
        }
        let &[store] = &new.stores[..] else { return false };
        let body = &self.blocks[last.block].body;
        let at = |i: u32| body.iter().position(|&x| x == i);
        let (Some(from), Some(stored), Some(to)) = (at(last.stop), at(store), at(next.stop)) else {
            return false;
        };
        if !(from < stored && stored < to) {
            return false;
        }
        let given: HashSet<u32> = last.swaps.iter().flat_map(|&k| swaps[k].reads.iter().copied()).collect();
        let written = written(from);
        // `made`: what comes from the earlier swap's values, in order; `rest`: all else.
        let (mut made, mut rest) = (Vec::new(), Vec::new());
        let mut from_given: HashSet<u32> = HashSet::new();
        for &i in &body[from + 1..to] {
            if i == last.second {
                continue;
            }
            let mut depends = given.contains(&i);
            for_each_operand(&self.insts[i as usize].op, |v| {
                depends |= matches!(v, V::Inst(x) if from_given.contains(&x));
            });
            if !given.contains(&i) && i != store {
                match &self.insts[i as usize].op {
                    Op::Store(..) | Op::AtomicRmw(..) | Op::CmpXchg(..) => return false,
                    Op::Load(..) if depends || written => return false,
                    Op::Call(..) => match self.class(effects, i) {
                        Effect::Writes => return false,
                        Effect::Reads if depends || written => return false,
                        _ => {}
                    },
                    _ => {}
                }
            }
            if depends {
                from_given.insert(i);
                made.push(i);
            } else {
                rest.push(i);
            }
        }
        if from_given.contains(&store) {
            return false;
        }
        let mut now = body[..from].to_vec();
        now.extend(rest);
        now.push(next.stop);
        now.extend(made);
        now.extend(&body[to + 1..]);
        self.blocks[last.block].body = now;
        last.swaps.extend(&next.swaps);
        last.stop = next.stop;
        last.second = next.second;
        true
    }

    /// A value that is `one` on a loop's first turn, `other` on the next, and so on by turns:
    /// a join at the loop's header `h`.
    fn turn_about(&mut self, g: &Graph, h: usize, one: u32, other: u32) -> V {
        let i32t = self.int(32);
        let (first, both) = (self.i32(one), self.i32(one ^ other));
        let now = self.phi(h, i32t);
        let then = self.bin(h, Bin::Xor, now, both);
        // (it reads only the join, so it can stand first and serve every latch)
        let made = self.blocks[h].body.pop().expect("just made");
        self.blocks[h].body.insert(0, made);
        let ways = g.preds[h].iter().map(|&p| (if g.dominates(h, p) { then } else { first }, p)).collect();
        self.set_phi(now, ways);
        now
    }

    /// Declares `dwords` of group memory (or one or two more) in place of what `lds` has.
    fn widen_group_memory(&mut self, lds: V, mut dwords: u32) -> u32 {
        let V::Global(n) = lds else { unreachable!("group memory is a global") };
        let at = self.globals[n as usize].ty;
        let TypeDef::Array(old, of) = self.types[at.0 as usize] else { unreachable!("group memory is an array") };
        // The type changes where it stands, so that every address made of it follows; a size
        // another array of the module has would make two types the same.
        while self.type_ids.contains_key(&TypeDef::Array(dwords, of)) {
            dwords += 1;
        }
        self.type_ids.remove(&TypeDef::Array(old, of));
        self.types[at.0 as usize] = TypeDef::Array(dwords, of);
        self.type_ids.insert(TypeDef::Array(dwords, of), at.0);
        dwords
    }
}

/// What to add to a console wave's exchange pair for its slot `k`: slot 0 is the pair itself, the
/// others lie past the group memory declared so far.
fn place_of(k: usize, room: Room) -> u32 {
    match k {
        0 => 0,
        _ => room.free + (k as u32 - 1) * 2 * room.waves,
    }
}

/// The header of the loop whose turns unit `u` can change slots with: the innermost loop around
/// it, where every way from it back to itself passes that header exactly once and comes by a
/// back edge.
fn turn_header(ways: &Ways, units: &[Unit], u: usize, from: (usize, usize), g: &Graph, all: &[Loop]) -> Option<usize> {
    let l = all.iter().find(|l| l.body[units[u].block])?;
    let h = l.header;
    // (a branch with both its sides on the header would need the join's value twice)
    if h == 0 || ways.next.iter().any(|n| n.iter().filter(|&&t| t == h).count() > 1) {
        return None;
    }
    // Not entered anew without a stop on the way: the turns would start over.
    let (_, edges) = ways.reach(units, from, None);
    if edges.iter().any(|&(p, t)| t == h && !l.body[p]) {
        return None;
    }
    // Not back to itself round the header ...
    let (stores, edges) = ways.reach(units, from, Some(h));
    if stores.contains(&u) || !edges.iter().any(|&(_, t)| t == h) {
        return None;
    }
    // ... nor a whole turn without it (the header is then passed twice between two swaps).
    let (_, edges) = ways.reach_past(units, h, u);
    if edges.iter().any(|&(p, t)| t == h && g.dominates(h, p)) {
        return None;
    }
    Some(h)
}

impl Ways {
    /// [`Self::reach`] from the start of block `h`, ending at the stores of unit `u` too.
    fn reach_past(&self, units: &[Unit], h: usize, u: usize) -> (HashSet<usize>, HashSet<(usize, usize)>) {
        let (stores, mut edges) = (HashSet::new(), HashSet::new());
        let mut entered = HashSet::from([h]);
        let mut work = vec![h];
        while let Some(b) = work.pop() {
            let ends = self.events[b].iter().any(|&(_, e)| match e {
                Event::Stop => true,
                Event::Second(v) => units[v].kept,
                Event::Store(v) => v == u,
            });
            if ends {
                continue;
            }
            for &t in &self.next[b] {
                edges.insert((b, t));
                if entered.insert(t) {
                    work.push(t);
                }
            }
        }
        (stores, edges)
    }
}

/// The pairs of dwords there can be for a console wave.
fn slots_for(room: Room) -> usize {
    SLOTS_MOST.min(1 + (GROUP_DWORDS.saturating_sub(room.dwords) / (2 * room.waves)) as usize)
}

/// Gives every unit slots no unit it may meet uses. `false`: one found none; its stop and those
/// of the units that lead to it now stay, and the walks are to be made again.
fn give_slots(swaps: &[Swap], units: &mut [Unit], reach: &[HashSet<usize>], room: Room) -> bool {
    let limit = slots_for(room);
    let meet = |a: usize, b: usize| reach[a].contains(&b) || reach[b].contains(&a);
    let mut given: Vec<usize> = Vec::new();
    for u in 0..units.len() {
        if swaps[units[u].swaps[0]].base.is_none() {
            continue;
        }
        let width = units[u].width();
        let mut slot = 0;
        while let Some(v) = given.iter().copied().find(|&v| {
            meet(u, v) && slot < units[v].slot + units[v].width() && units[v].slot < slot + width
        }) {
            slot = units[v].slot + units[v].width();
        }
        if slot + width > limit {
            // (once nothing leads to it or from it, the first slots are its own, and
            // `share_stops` made no unit wider than there are)
            for v in 0..units.len() {
                if v == u || reach[v].contains(&u) {
                    units[v].kept = true;
                    units[v].turns = None;
                }
            }
            return false;
        }
        units[u].slot = slot;
        given.push(u);
    }
    true
}

#[cfg(test)]
mod tests;

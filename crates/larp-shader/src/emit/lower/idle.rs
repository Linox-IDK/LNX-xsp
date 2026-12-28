//! Work skipped when no lane needs it: guards, spans and the reads left out.

use super::*;

impl<'a> Lower<'a> {
    pub(super) fn guard(&mut self, b: usize, i: usize) -> Result<Option<V>, Why> {
        if self.unguarded {
            return Ok(None);
        }
        let g = match self.x.st.guards[b][i] {
            None => None,
            Some(g) => Some(self.boolean(g, self.cur)?),
        };
        // Behind a branch a stripped form left out, a lane that was not in EXEC there
        // writes and stores nothing, whatever the guard says: no instruction of the region
        // runs such a lane on the console (`settle_left`), and here it may have come by a
        // way (`ir::ways`, the scalars of a wave that skipped its loads) that the guard's
        // path conditions do not describe.
        let Some(Gone { stays, .. }) = self.gone(b)? else {
            return Ok(g);
        };
        let Some(g) = g else { return Ok(Some(stays)) };
        if let Some(&both) = self.live_guards.get(&(self.cur, g)) {
            return Ok(Some(both));
        }
        let both = self.s.m.bin(self.cur, Bin::And, g, stays);
        self.live_guards.insert((self.cur, g), both);
        Ok(Some(both))
    }

    /// Whether this thread's wave is gone in IR block `b`, and its lane ([`Gone`]): `None`
    /// where no branch left out by a stripped form lies before `b` ([`crate::ir::left`]).
    ///
    /// The console's wave takes such a branch when none of its lanes is left in EXEC and
    /// then runs nothing of the region behind it. Here every lane goes on, so that the
    /// group's barriers in the region are reached by all of its threads; and what the
    /// console does not run must not happen. At an early-out a gone wave ends where every
    /// lane of its host wave stands at the branch together ([`Gone::ended`]). Else it walks
    /// the region inert: its memory loads are skipped ([`Span`]), its writes and stores
    /// are held off lane by lane ([`Self::guard`]), and its loops are left at their next
    /// test ([`Self::exit`]). The wave's scalars are then not the console's (the loads give
    /// zero), which nothing sees: no instruction of the region runs a lane that was not in
    /// EXEC at the branch, and none after it reads a scalar the region wrote
    /// ([`Self::settle_left`], `ir::without_skips`).
    ///
    /// Who answers "no lane is left":
    /// - the host wave, by a ballot of its lanes, where the region holds no meeting of the
    ///   group. Nothing the wave does or leaves undone there reaches another wave, and its
    ///   own lanes are all masked, so it may go its own way through the region whether or
    ///   not the other half of its console wave has lanes.
    /// - where the region holds a meeting (an exchange between the halves of a console
    ///   wave, a barrier before an LDS access, the title's own barrier), each host wave puts
    ///   its ballot in its dword of group memory, the group meets, and every thread reads
    ///   back; the group meets again before the dwords are written anew. In a group of one
    ///   console wave that answer is the console's own test. In a group of several, each
    ///   console wave reads its own two dwords where it ends at the branch (the threads that
    ///   have not ended meet without it, as on the console) or where every meeting of the
    ///   region lies on every way through it and in none of its loops (an inert wave meets
    ///   as often as a live one); elsewhere every thread reads all of them, and a console
    ///   wave with no lane left walks the region as before while another wave of its group
    ///   has one: that case is not exact.
    ///
    /// A branch nested in the region of another is gone where its own answer says so or
    /// the outer one's did.
    pub(super) fn gone(&mut self, b: usize) -> Result<Option<Gone>, Why> {
        let Some(k) = self.inner.get(b).copied().flatten() else {
            return Ok(None);
        };
        self.gone_site(k)
    }

    /// [`Self::gone`] behind branch `k` of `left`.
    pub(super) fn gone_site(&mut self, k: usize) -> Result<Option<Gone>, Why> {
        if let Some(&r) = self.gone.get(&k) {
            return Ok(Some(r));
        }
        let site = self.left[k].block;
        let around = self.gone(site)?;
        let at = self.tail[site].ok_or("a branch left out that is lowered after its region")?;
        let &left = self.x.st.left.get(&site).ok_or("a branch left out without its lane mask")?;
        let mut leaves = self.boolean(left, at)?;
        if let Some(around) = around {
            leaves = self.s.m.bin(at, Bin::Or, leaves, around.leaves);
        }
        let t = self.s.m.bool(true);
        let stays = self.s.m.bin(at, Bin::Xor, leaves, t);
        let i1t = self.s.t.i1;
        let mut some = self.s.op(at, "waveAnyTrue", Attr::NoUnwind, i1t, 113, &[stays]);
        self.s.flags |= flags::WAVE_OPS;
        // At an early-out a gone wave ends, as the console's does, and walks nothing of the
        // region. Every lane of the host wave must be at the branch together for its answer
        // to speak for all of them. (A branch whose block closes a loop keeps its iteration
        // test: no end there.)
        let whole = self.every.as_ref().is_some_and(|e| e[site]);
        let ends = self.left[k].ends
            && whole
            && !self.s.pixel
            && matches!(self.s.m.term(at), Some(Term::Br(_)));
        if self.ask.contains(&site)
            && let Some(slot) = self.gone_slot
        {
            if !whole {
                need(site);
                return Err("a branch left out before a meeting where not every lane runs");
            }
            let group = self.s.threads.map_or(0, |t| t.iter().product::<u32>());
            // Each console wave answers for itself (its two host waves' dwords) where its
            // going differs from the group's in nothing another wave meets: it ends there,
            // or the region's meetings are on every way through it ([`Self::settle_left`]).
            // Else every host wave of the group answers together.
            let console = group > 64 && group.is_multiple_of(64) && (ends || self.wavewise.contains(&site));
            let own = match self.gone_own {
                Some(v) => v,
                None => {
                    // (host waves of 32 hold threads 32k..32k+31 of the group, `wave_base`)
                    let e = self.s.entry;
                    let thread = self.console_thread();
                    let five = self.s.m.i32(5);
                    let wave = self.s.m.bin(e, Bin::LShr, thread, five);
                    let base = self.s.m.i32(slot);
                    let v = self.s.m.bin(e, Bin::Add, base, wave);
                    self.gone_own = Some(v);
                    v
                }
            };
            let i32t = self.s.t.i32;
            let lds = self.s.lds();
            let mine = self.s.m.cast(at, Cast::ZExt, some, i32t);
            let ptr = self.s.m.element(at, lds, own);
            self.s.m.store(at, ptr, mine);
            self.group_sync(at);
            let mut all = self.s.m.i32(0);
            if console {
                // (the console wave's host waves are 2c and 2c + 1)
                let base = self.s.m.i32(slot);
                let wave = self.s.m.bin(at, Bin::Sub, own, base);
                let one = self.s.m.i32(1);
                let other = self.s.m.bin(at, Bin::Xor, wave, one);
                let other = self.s.m.bin(at, Bin::Add, base, other);
                for k in [own, other] {
                    let ptr = self.s.m.element(at, lds, k);
                    let x = self.s.m.load(at, ptr);
                    all = self.s.m.bin(at, Bin::Or, all, x);
                }
            } else {
                for w in 0..group.div_ceil(32) {
                    let k = self.s.m.i32(slot + w);
                    let ptr = self.s.m.element(at, lds, k);
                    let x = self.s.m.load(at, ptr);
                    all = self.s.m.bin(at, Bin::Or, all, x);
                }
            }
            // the dwords are written again only after every thread read them
            self.group_sync(at);
            let z = self.s.m.i32(0);
            some = self.s.m.cmp(at, pred::NE, all, z);
        }
        let mut gone = self.s.m.bin(at, Bin::Xor, some, t);
        // A wave gone at a branch around this one is gone here, whoever answered there.
        if let Some(around) = around
            && !around.ended
        {
            gone = self.s.m.bin(at, Bin::Or, gone, around.gone);
        }
        let live = self.s.m.bin(at, Bin::Xor, gone, t);
        // The end: it misses no meeting where the host wave answered (its region holds
        // none, and an early-out's region runs to the end of the program), where the group
        // did (every thread of the group ends) or where a console wave did (the threads of
        // the group that have not ended meet without it, as on the console).
        if ends && let Some(Term::Br(next)) = self.s.m.term(at) {
            let end = self.s.m.new_block();
            self.s.m.terminate(end, Term::Ret);
            self.s.m.terminate(at, Term::CondBr(gone, end, next));
            let f = self.s.m.bool(false);
            let r = Gone { gone: f, live: t, leaves, stays, ended: true };
            self.gone.insert(k, r);
            return Ok(Some(r));
        }
        let r = Gone { gone, live, leaves, stays, ended: false };
        self.gone.insert(k, r);
        Ok(Some(r))
    }

    /// Opens a [`Span`] at the current block unless one is open: `live` is "the wave is
    /// not gone".
    pub(super) fn open_span(&mut self, live: V) {
        if self.span.is_some() {
            return;
        }
        let (then, join) = (self.s.m.new_block(), self.s.m.new_block());
        self.s.m.terminate(self.cur, Term::CondBr(live, then, join));
        self.span = Some(Span { head: self.cur, join, written: Vec::new() });
        self.cur = then;
    }

    /// Ends the open [`Span`], if any: what its loads wrote is, from here on, what they
    /// loaded or what a wave that skipped them holds.
    pub(super) fn close_span(&mut self) {
        let Some(span) = self.span.take() else { return };
        let tail = self.cur;
        self.s.m.terminate(tail, Term::Br(span.join));
        self.cur = span.join;
        for (v, other) in span.written {
            let inside = match self.vals.get(&v) {
                Some(&Val::I32(x)) | Some(&Val::Bit(x)) => x,
                _ => continue,
            };
            let ty = self.s.m.type_of(inside);
            let phi = self.s.m.phi(span.join, ty);
            self.s.m.set_phi(phi, vec![(inside, tail), (other, span.head)]);
            let val = match self.vals[&v] {
                Val::Bit(_) => Val::Bit(phi),
                _ => Val::I32(phi),
            };
            self.vals.insert(v, val);
            // (a float made of it inside the span is not there on the other way)
            self.floats.remove(&v);
        }
    }

    /// One memory load behind [`Self::gone`], lowered by `lower` inside the open [`Span`].
    pub(super) fn spanned(
        &mut self,
        inst: &Inst,
        live: V,
        lower: impl FnOnce(&mut Self) -> Result<(), Why>,
    ) -> Result<(), Why> {
        self.open_span(live);
        // What a wave that skips the load holds in each register it writes.
        let mut others = Vec::new();
        for &(reg, new) in &inst.writes {
            let old = match reg {
                Reg::V(_) => inst.read(reg),
                _ => None,
            };
            let span = self.span.as_ref().expect("open");
            let kept = old.and_then(|old| {
                span.written.iter().find(|w| w.0 == old).map(|w| w.1).or(match self.vals.get(&old) {
                    Some(&Val::I32(x)) => Some(x),
                    _ => None,
                })
            });
            others.push((new, reg, kept));
        }
        let meets = self.meets.len();
        let r = lower(self);
        if self.meets.len() != meets {
            return Err("a meeting inside a load that a wave with no lane left skips");
        }
        for (new, reg, kept) in others {
            let other = match (self.vals.get(&new), reg) {
                (Some(Val::Bit(_)), _) => self.s.m.bool(false),
                (Some(Val::I32(_)), _) => kept.unwrap_or_else(|| self.s.m.i32(0)),
                _ => continue,
            };
            if let Some(span) = self.span.as_mut() {
                span.written.push((new, other));
            }
        }
        r
    }

    /// After lowering: the branches left out by a stripped form whose answer the lowering
    /// used and took from the host wave alone, though the region behind them holds a
    /// meeting of the group ([`Self::gone`]). They are lowered again with the group's
    /// answer; a branch whose region the argument of `gone` does not cover stops the form.
    pub(super) fn settle_left(&mut self) -> Result<(), Stop> {
        if self.left.is_empty() {
            return Ok(());
        }
        let p = self.x.p;
        let offset = |b: usize| p.blocks[b].insts.last().map_or(p.blocks[b].offset, |i| i.machine.offset);
        for site in &self.left {
            // No lane wakes in the region that was not in EXEC at the branch (what a
            // whole-wave section does to every lane is not seen outside it), and the
            // region hands on no such lane.
            let woken = self.x.st.revived.iter().any(|&(x, i)| {
                site.region[x]
                    && !self.sections.get(&x).is_some_and(|s| s.iter().any(|(start, sec)| i >= *start && i < sec.end))
            });
            if woken || self.x.st.leaks.contains(&site.block) {
                return Err(unsupported(offset(site.block), "a branch left out whose region wakes lanes it had masked"));
            }
        }
        let mut more: Vec<usize> = Vec::new();
        loop {
            let before = more.len();
            for (k, site) in self.left.iter().enumerate() {
                if !self.gone.contains_key(&k) || self.ask.contains(&site.block) || more.contains(&site.block) {
                    continue;
                }
                // (a branch that will ask the group meets it where it stands)
                let meets = self.meets.iter().chain(&more).any(|&m| site.region[m]);
                if meets {
                    more.push(site.block);
                }
            }
            if more.len() == before {
                break;
            }
        }
        // Lanes left loops on their own behind a branch whose region holds a meeting they
        // might then miss, or reach more than once: again, with the wave.
        let held: Vec<usize> = (0..self.left.len())
            .filter(|&k| self.gone.contains_key(&k) && self.alone(k) && !self.steady(k, &more))
            .map(|k| self.left[k].block)
            .collect();
        if !more.is_empty() || !held.is_empty() {
            return Err(Stop::Ask(more, held, Vec::new()));
        }
        // Branches that ask the group where each console wave may answer for itself: every
        // meeting of the region (its own included) lies on every way through it and in
        // none of its loops, so a console wave gone there, walking the region inert by the
        // ways of its own registers, meets the group as often as one that is not.
        let group = self.s.threads.map_or(0, |t| t.iter().product::<u32>());
        let own: Vec<usize> = (0..self.left.len())
            .filter(|&k| {
                let site = self.left[k].block;
                group > 64
                    && group.is_multiple_of(64)
                    && self.gone.contains_key(&k)
                    && self.ask.contains(&site)
                    && !self.wavewise.contains(&site)
                    && self.steady(k, &[])
            })
            .map(|k| self.left[k].block)
            .collect();
        if own.is_empty() { Ok(()) } else { Err(Stop::Ask(Vec::new(), Vec::new(), own)) }
    }

    /// Whether a lane that was out of EXEC at branch `k` of `left` takes the ways out of
    /// the region's loops on its own ([`Self::exit`]), rather than with its wave when the
    /// wave is gone: where the program has no cross-lane code (no ballot or lane read
    /// could count the lane in by a mask evaluated on the way it took) and every meeting
    /// in the region is passed exactly once whatever the way ([`Self::steady`]).
    pub(super) fn alone(&self, k: usize) -> bool {
        !self.console_lanes && !self.together.contains(&self.left[k].block)
    }

    /// Whether every meeting in the region of branch `k` of `left` (those the lowering made,
    /// and those the branches of `more` will make where they stand) lies on every way
    /// through the region and in none of its loops.
    pub(super) fn steady(&self, k: usize, more: &[usize]) -> bool {
        let p = self.x.p;
        let n = p.blocks.len();
        let site = &self.left[k];
        let Exit::Jump(first) = p.blocks[site.block].exit else {
            return false;
        };
        let meets: Vec<usize> = self.meets.iter().chain(more).copied().filter(|&m| site.region[m]).collect();
        meets.iter().all(|&m| {
            // in a loop of the region: the meeting's block reaches itself
            let mut seen = vec![false; n];
            let mut stack = p.blocks[m].exit.successors();
            while let Some(x) = stack.pop() {
                if x == m {
                    return false;
                }
                if seen[x] || !site.region[x] {
                    continue;
                }
                seen[x] = true;
                stack.extend(p.blocks[x].exit.successors());
            }
            // missed by some way: the region's end is reached without the block
            let mut seen = vec![false; n];
            let mut stack = vec![first];
            while let Some(x) = stack.pop() {
                if x == m || seen[x] {
                    continue;
                }
                if !site.region[x] || p.blocks[x].exit.successors().is_empty() {
                    return false;
                }
                seen[x] = true;
                stack.extend(p.blocks[x].exit.successors());
            }
            true
        })
    }
}

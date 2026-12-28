//! The pass against two halves that really race: random programs, run as written and as settled
//! under many orders, with every pair of touches of one dword checked for a stop between them.

use super::super::{Attr, Cast, Const, pred};
use super::*;

const WAVE_DWORDS: u32 = 4;

/// A program being written, with its swaps noted as the lowering notes them.
struct Kit {
    m: Module,
    lds: V,
    /// 0 in the lower half, 1 in the upper.
    half: V,
    /// The console wave's exchange pair.
    pair: V,
    stop: V,
    out: V,
    read: V,
    ask: V,
    swaps: Vec<Swap>,
    waves: u32,
}

fn id(v: V) -> u32 {
    let V::Inst(i) = v else { panic!("an instruction") };
    i
}

impl Kit {
    fn new(waves: u32) -> Kit {
        let mut m = Module::default();
        let (i32t, void) = (m.int(32), m.void());
        let two = m.func_ty(void, vec![i32t, i32t]);
        m.ptr(two);
        let one = m.func_ty(i32t, vec![i32t, i32t]);
        m.ptr(one);
        let stop = m.function("dx.op.barrier", two, Some(Attr::NoDuplicate), false);
        let out = m.function("dx.op.bufferStore.i32", two, Some(Attr::NoUnwind), false);
        let read = m.function("dx.op.bufferLoad.i32", one, Some(Attr::ReadOnly), false);
        let ask = m.function("dx.op.waveMultiPrefixOp.i32", one, Some(Attr::NoUnwind), false);
        let input = m.function("dx.op.threadId.i32", one, Some(Attr::ReadNone), false);
        let main_ty = m.func_ty(void, vec![]);
        m.ptr(main_ty);
        m.function("main", main_ty, None, true);
        let arr = m.array(WAVE_DWORDS + 2 * waves, i32t);
        let lds = m.global("lds", arr, 3);
        let b = m.new_block();
        let (k0, k1) = (m.i32(0), m.i32(1));
        let half = m.call(b, input, vec![k0, k0]);
        let wave = m.call(b, input, vec![k1, k0]);
        let twice = m.bin(b, Bin::Shl, wave, k1);
        let first = m.i32(WAVE_DWORDS);
        let pair = m.bin(b, Bin::Add, first, twice);
        Kit { m, lds, half, pair, stop, out, read, ask, swaps: Vec::new(), waves }
    }

    fn room(&self) -> Room {
        Room { waves: self.waves, free: 2 * self.waves, dwords: WAVE_DWORDS + 2 * self.waves }
    }

    fn meet(&mut self, b: usize) -> V {
        let (op, mode) = (self.m.i32(80), self.m.i32(9));
        self.m.call(b, self.stop, vec![op, mode])
    }

    /// `Lower::exchange_halves`.
    fn swap(&mut self, b: usize, mine: V) -> (V, V) {
        let (k0, k1) = (self.m.i32(0), self.m.i32(1));
        let base = self.m.bin(b, Bin::Add, self.pair, k0);
        let at = self.m.bin(b, Bin::Add, base, self.half);
        let p = self.m.element(b, self.lds, at);
        let store = self.m.store(b, p, mine);
        let stop = self.meet(b);
        let next = self.m.bin(b, Bin::Add, base, k1);
        let (p0, p1) = (self.m.element(b, self.lds, base), self.m.element(b, self.lds, next));
        let (lo, hi) = (self.m.load(b, p0), self.m.load(b, p1));
        let second = self.meet(b);
        self.swaps.push(Swap {
            base: Some(id(base)),
            kind: 0,
            stores: vec![id(store)],
            stop: id(stop),
            reads: vec![id(lo), id(hi)],
            second: id(second),
        });
        (lo, hi)
    }

    fn write(&mut self, b: usize, to: u32, x: V) {
        let to = self.m.i32(to);
        self.m.call(b, self.out, vec![to, x]);
    }

    fn settle(&mut self) -> Settled {
        let swaps = std::mem::take(&mut self.swaps);
        let done = self.m.settle_swaps(&swaps, self.lds, self.room());
        self.m.write();
        done
    }

    fn stops(&self) -> usize {
        self.m.blocks.iter().flat_map(|b| &b.body).filter(|&&i| self.m.is_stop(i)).count()
    }
}

/// What one half did: its writes to a buffer, and each touch of the program's own memory with
/// the stops passed before it and whether it writes.
#[derive(Default, PartialEq, Debug, Clone)]
struct Trace {
    writes: Vec<(u64, u64)>,
    touches: Vec<(u32, bool)>,
}

struct Half {
    vals: Vec<Option<u64>>,
    at: (usize, usize),
    from: usize,
    stops: u32,
    waiting: bool,
    done: bool,
    trace: Trace,
}

/// Runs the halves of one group in an order `rng` picks and gives their traces. A dword of group
/// memory touched by both, one of them writing, with no stop between: a panic.
fn run(m: &Module, waves: u32, seed: u32, mut rng: u64) -> Vec<Trace> {
    let mut next = move |n: u64| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng >> 11) % n
    };
    let TypeDef::Array(dwords, _) = m.types[m.globals[0].ty.0 as usize] else { panic!("an array") };
    let mut memory = vec![0u64; dwords as usize];
    // per dword: the last write (half, its stops), and the last read by each half
    let mut wrote: Vec<Option<(usize, u32)>> = vec![None; memory.len()];
    let mut looked: Vec<Vec<Option<u32>>> = vec![vec![None; 2 * waves as usize]; memory.len()];
    let mut halves: Vec<Half> = (0..2 * waves)
        .map(|_| Half {
            vals: vec![None; m.insts.len()],
            at: (0, 0),
            from: usize::MAX,
            stops: 0,
            waiting: false,
            done: false,
            trace: Trace::default(),
        })
        .collect();
    for _ in 0..200_000 {
        if halves.iter().all(|h| h.done) {
            return halves.into_iter().map(|h| h.trace).collect();
        }
        if halves.iter().all(|h| h.waiting || h.done) {
            assert!(halves.iter().all(|h| !h.done), "a half ended while the other waits");
            for h in &mut halves {
                h.waiting = false;
                h.stops += 1;
            }
        }
        let ready: Vec<usize> = (0..halves.len()).filter(|&k| !halves[k].waiting && !halves[k].done).collect();
        let who = ready[next(ready.len() as u64) as usize];
        // a stretch at a time, so that one half can run far ahead of the other
        for _ in 0..1 + next(40) {
            let h = &mut halves[who];
            if h.waiting || h.done {
                break;
            }
            let eval = |vals: &[Option<u64>], v: V| match v {
                V::Inst(i) => vals[i as usize].expect("a value defined before its use"),
                V::Const(c) => match m.consts[c as usize].1 {
                    Const::Int(x) => x as u64 & 0xFFFF_FFFF,
                    _ => 0,
                },
                _ => 0,
            };
            let (b, k) = h.at;
            if k == 0 {
                let joined: Vec<(u32, u64)> = m.blocks[b]
                    .phis
                    .iter()
                    .map(|&p| {
                        let Op::Phi(ways) = &m.insts[p as usize].op else { panic!("a join") };
                        let v = ways.iter().find(|x| x.1 == h.from).expect("a value for the edge").0;
                        (p, eval(&h.vals, v))
                    })
                    .collect();
                for (p, x) in joined {
                    h.vals[p as usize] = Some(x);
                }
            }
            let Some(&i) = m.blocks[b].body.get(k) else {
                h.from = b;
                h.at = match m.blocks[b].term.expect("an end") {
                    Term::Ret => {
                        h.done = true;
                        break;
                    }
                    Term::Br(t) => (t, 0),
                    Term::CondBr(c, t, f) => (if eval(&h.vals, c) & 1 != 0 { t } else { f }, 0),
                };
                continue;
            };
            h.at.1 += 1;
            let low = |x: u64| x & 0xFFFF_FFFF;
            let r = match &m.insts[i as usize].op {
                Op::Bin(op, x, y) => {
                    let (x, y) = (eval(&h.vals, *x), eval(&h.vals, *y));
                    low(match op {
                        Bin::Add => x.wrapping_add(y),
                        Bin::Sub => x.wrapping_sub(y),
                        Bin::Mul => x.wrapping_mul(y),
                        Bin::And => x & y,
                        Bin::Or => x | y,
                        Bin::Xor => x ^ y,
                        Bin::Shl => x << (y & 31),
                        Bin::LShr => x >> (y & 31),
                        _ => panic!("not made here"),
                    })
                }
                Op::Cmp(p, x, y) => {
                    let (x, y) = (eval(&h.vals, *x), eval(&h.vals, *y));
                    u64::from(match *p {
                        pred::EQ => x == y,
                        pred::NE => x != y,
                        pred::IULT => x < y,
                        pred::IUGE => x >= y,
                        pred::IUGT => x > y,
                        pred::IULE => x <= y,
                        _ => panic!("not made here"),
                    })
                }
                Op::Select(c, t, f) => eval(&h.vals, if eval(&h.vals, *c) & 1 != 0 { *t } else { *f }),
                Op::Cast(Cast::ZExt | Cast::Bitcast | Cast::Trunc, x) => eval(&h.vals, *x),
                Op::Gep(_, p, at) => {
                    assert!(matches!(p, V::Global(0)), "an address in group memory");
                    let at = eval(&h.vals, at[1]);
                    assert!(at < u64::from(dwords), "dword {at} of {dwords}");
                    at
                }
                Op::Load(p) => {
                    let at = eval(&h.vals, *p) as usize;
                    if let Some((w, stops)) = wrote[at] {
                        assert!(w == who || stops < h.stops, "half {who} reads dword {at} while {w} writes it");
                    }
                    looked[at][who] = Some(h.stops);
                    if at < WAVE_DWORDS as usize {
                        h.trace.touches.push((h.stops, false));
                    }
                    memory[at]
                }
                Op::Store(p, x) => {
                    let at = eval(&h.vals, *p) as usize;
                    for (r, stops) in looked[at].iter().enumerate() {
                        assert!(
                            r == who || stops.is_none_or(|s| s < h.stops),
                            "half {who} writes dword {at} while {r} reads it"
                        );
                    }
                    if let Some((w, stops)) = wrote[at] {
                        assert!(w == who || stops < h.stops, "halves {w} and {who} write dword {at}");
                    }
                    wrote[at] = Some((who, h.stops));
                    if at < WAVE_DWORDS as usize {
                        h.trace.touches.push((h.stops, true));
                    }
                    memory[at] = eval(&h.vals, *x);
                    0
                }
                Op::Call(f, args) => {
                    let a: Vec<u64> = args.iter().map(|&v| eval(&h.vals, v)).collect();
                    match m.funcs[*f as usize].name.as_str() {
                        "dx.op.barrier" => {
                            h.waiting = true;
                            0
                        }
                        "dx.op.threadId.i32" => (who as u64) >> a[0] & if a[0] == 0 { 1 } else { u64::MAX },
                        "dx.op.bufferLoad.i32" => {
                            h.trace.touches.push((h.stops, false));
                            low((a[0] ^ u64::from(seed)).wrapping_mul(0x9E37_79B9) ^ a[1])
                        }
                        // what this half's lanes answer: its own
                        "dx.op.waveMultiPrefixOp.i32" => {
                            low((a[0] ^ who as u64).wrapping_mul(0x85EB_CA6B).wrapping_add(a[1]))
                        }
                        "dx.op.bufferStore.i32" => {
                            h.trace.touches.push((h.stops, true));
                            h.trace.writes.push((a[0], a[1]));
                            0
                        }
                        name => panic!("{name}"),
                    }
                }
                op => panic!("not made here: {op:?}"),
            };
            h.vals[i as usize] = Some(r);
        }
    }
    panic!("the halves never end");
}

/// Both programs under many orders: the same writes, and no two touches of the program's own
/// memory, one of them a write, that had a stop between them without one now.
fn alike(before: &Module, after: &Module, waves: u32, seed: u32) {
    let want = run(before, waves, seed, 0x1234_5678_9ABC_DEF1);
    for order in 1..8u64 {
        let got = run(after, waves, seed, order.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        for (w, g) in want.iter().zip(&got) {
            assert_eq!(w.writes, g.writes);
            assert_eq!(w.touches.len(), g.touches.len());
            // (each write against all before it and all after, where a stop stood between them)
            for (k, &(at, writes)) in w.touches.iter().enumerate().filter(|t| t.1.1) {
                assert_eq!(writes, g.touches[k].1);
                let before = w.touches[..k].iter().rposition(|t| t.0 < at);
                let after = w.touches[k..].iter().position(|t| t.0 > at).map(|n| k + n);
                assert!(before.is_none_or(|n| g.touches[n].0 < g.touches[k].0), "a stop too few before a write");
                assert!(after.is_none_or(|n| g.touches[n].0 > g.touches[k].0), "a stop too few after a write");
            }
        }
    }
}

/// `make` twice (the same program), one settled: checked against each other, also cleaned up.
fn check(waves: u32, make: impl Fn(&mut Kit)) -> (Settled, Kit) {
    let build = || {
        let mut k = Kit::new(waves);
        make(&mut k);
        k
    };
    let before = build();
    let mut after = build();
    let written = after.swaps.len() as u32;
    let program_stops = after.stops() as u32 - 2 * written;
    let done = after.settle();
    assert_eq!(done.before, 2 * written);
    assert_eq!(after.stops() as u32, done.after + program_stops);
    for seed in 0..4 {
        alike(&before.m, &after.m, waves, seed);
    }
    let mut cleaned = build();
    cleaned.settle();
    cleaned.m.optimise(super::super::opt::ALL);
    cleaned.m.write();
    let want = run(&before.m, waves, 1, 77);
    for order in 1..6 {
        let got = run(&cleaned.m, waves, 1, order * 7919);
        assert!(want.iter().zip(&got).all(|(w, g)| w.writes == g.writes), "after the clean-up");
    }
    (done, after)
}

fn mine(k: &mut Kit, b: usize, x: V) -> V {
    let salt = k.m.i32(5);
    k.m.call(b, k.ask, vec![x, salt])
}

fn both(k: &mut Kit, b: usize, (lo, hi): (V, V)) -> V {
    k.m.bin(b, Bin::Add, lo, hi)
}

#[test]
fn two_swaps_that_need_nothing_of_each_other_share_one_stop() {
    let (done, _) = check(1, |k| {
        let (one, two) = (k.m.i32(1), k.m.i32(2));
        let (a, b) = (mine(k, 0, one), mine(k, 0, two));
        let x = k.swap(0, a);
        let y = k.swap(0, b);
        let (x, y) = (both(k, 0, x), both(k, 0, y));
        k.write(0, 1, x);
        k.write(0, 2, y);
        k.m.terminate(0, Term::Ret);
    });
    assert_eq!((done.before, done.after), (4, 1));
}

#[test]
fn a_chain_of_swaps_keeps_one_stop_each() {
    let (done, _) = check(1, |k| {
        let mut x = k.m.i32(1);
        for _ in 0..5 {
            let a = mine(k, 0, x);
            let got = k.swap(0, a);
            x = both(k, 0, got);
        }
        k.write(0, 1, x);
        k.m.terminate(0, Term::Ret);
    });
    assert_eq!((done.before, done.after), (10, 5));
    // two pairs of dwords by turns are enough for a chain
    assert_eq!(done.dwords, WAVE_DWORDS + 2 + 2);
}

/// `for (n = 0; n != 6; n++)` around `turn`, which gives the value it carries.
fn repeat(k: &mut Kit, before: usize, x: V, turn: impl Fn(&mut Kit, usize, V) -> (usize, V)) -> (usize, V) {
    let i32t = k.m.int(32);
    let (head, exit) = (k.m.new_block(), k.m.new_block());
    k.m.terminate(before, Term::Br(head));
    let (n, carried) = (k.m.phi(head, i32t), k.m.phi(head, i32t));
    let (end, y) = turn(k, head, carried);
    let (zero, one, six) = (k.m.i32(0), k.m.i32(1), k.m.i32(6));
    let more = k.m.bin(end, Bin::Add, n, one);
    let c = k.m.cmp(end, pred::NE, more, six);
    k.m.terminate(end, Term::CondBr(c, head, exit));
    k.m.set_phi(n, vec![(zero, before), (more, end)]);
    k.m.set_phi(carried, vec![(x, before), (y, end)]);
    (exit, y)
}

#[test]
fn a_swap_each_turn_of_a_loop_changes_dwords_by_turns() {
    let (done, _) = check(1, |k| {
        let one = k.m.i32(1);
        let (b, x) = repeat(k, 0, one, |k, b, x| {
            let a = mine(k, b, x);
            let got = k.swap(b, a);
            (b, both(k, b, got))
        });
        k.write(b, 1, x);
        k.m.terminate(b, Term::Ret);
    });
    assert_eq!((done.before, done.after), (2, 1));
}

#[test]
fn a_loop_in_a_loop_that_would_start_its_turns_over_keeps_its_stop() {
    let (done, _) = check(1, |k| {
        let one = k.m.i32(1);
        let (b, x) = repeat(k, 0, one, |k, b, x| {
            repeat(k, b, x, |k, b, x| {
                let a = mine(k, b, x);
                let got = k.swap(b, a);
                (b, both(k, b, got))
            })
        });
        k.write(b, 1, x);
        k.m.terminate(b, Term::Ret);
    });
    assert_eq!((done.before, done.after), (2, 2));
}

#[test]
fn a_swap_some_turns_skip_keeps_its_stop() {
    // (turns are counted at the loop's header, so a skipped one would bring the same dwords)
    let (done, _) = check(1, |k| {
        let one = k.m.i32(1);
        let i32t = k.m.int(32);
        let (b, x) = repeat(k, 0, one, |k, b, x| {
            let (then, join) = (k.m.new_block(), k.m.new_block());
            let (k1, k0, seven) = (k.m.i32(1), k.m.i32(0), k.m.i32(7));
            let odd = k.m.bin(b, Bin::And, x, k1);
            let c = k.m.cmp(b, pred::NE, odd, k0);
            k.m.terminate(b, Term::CondBr(c, then, join));
            let a = mine(k, then, x);
            let got = k.swap(then, a);
            let y = both(k, then, got);
            k.m.terminate(then, Term::Br(join));
            let z = k.m.phi(join, i32t);
            let other = k.m.bin(b, Bin::Add, x, seven);
            k.m.set_phi(z, vec![(y, then), (other, b)]);
            (join, z)
        });
        k.write(b, 1, x);
        k.m.terminate(b, Term::Ret);
    });
    assert_eq!((done.before, done.after), (2, 2));
}

#[test]
fn a_write_of_the_program_between_two_swaps_keeps_them_apart() {
    let (done, _) = check(1, |k| {
        let (one, two) = (k.m.i32(1), k.m.i32(2));
        let (a, b) = (mine(k, 0, one), mine(k, 0, two));
        let x = k.swap(0, a);
        k.write(0, 9, one);
        let y = k.swap(0, b);
        let (x, y) = (both(k, 0, x), both(k, 0, y));
        k.write(0, 1, x);
        k.write(0, 2, y);
        k.m.terminate(0, Term::Ret);
    });
    assert_eq!((done.before, done.after), (4, 2));
}

#[test]
fn a_read_stays_behind_the_writes_a_shared_stop_ordered() {
    let program = |first_writes: bool| {
        check(1, move |k| {
            let (one, two) = (k.m.i32(1), k.m.i32(2));
            let (a, b) = (mine(k, 0, one), mine(k, 0, two));
            if first_writes {
                k.write(0, 9, one);
            }
            let x = k.swap(0, a);
            let r = k.m.call(0, k.read, vec![one, two]);
            let y = k.swap(0, b);
            let (x, y) = (both(k, 0, x), both(k, 0, y));
            let x = k.m.bin(0, Bin::Xor, x, r);
            k.write(0, 1, x);
            k.write(0, 2, y);
            k.m.terminate(0, Term::Ret);
        })
        .0
        .after
    };
    assert_eq!(program(true), 2);
    assert_eq!(program(false), 1);
}

#[test]
fn a_group_of_several_console_waves_changes_only_what_all_of_them_make_once() {
    let (done, _) = check(2, |k| {
        let one = k.m.i32(1);
        let a = mine(k, 0, one);
        let got = k.swap(0, a);
        let x = both(k, 0, got);
        let (b, x) = repeat(k, 0, x, |k, b, x| {
            let a = mine(k, b, x);
            let got = k.swap(b, a);
            (b, both(k, b, got))
        });
        let a = mine(k, b, x);
        let got = k.swap(b, a);
        let x = both(k, b, got);
        k.write(b, 1, x);
        k.m.terminate(b, Term::Ret);
    });
    // the first and the last lose their second stop, the loop's keeps it
    assert_eq!((done.before, done.after), (6, 4));
}

#[test]
fn dwords_that_do_not_move_keep_a_stop_between_two_of_their_kind() {
    let program = |apart: bool| {
        let (done, _) = check(1, move |k| {
            let one = k.m.i32(1);
            let a = mine(k, 0, one);
            let x = k.swap(0, a);
            let x = both(k, 0, x);
            if apart {
                k.meet(0);
            }
            let a = mine(k, 0, x);
            let y = k.swap(0, a);
            let y = both(k, 0, y);
            for s in &mut k.swaps {
                s.base = None;
                s.kind = 1;
            }
            k.write(0, 1, y);
            k.m.terminate(0, Term::Ret);
        });
        done.after
    };
    assert_eq!(program(false), 3);
    assert_eq!(program(true), 2);
}

#[test]
fn full_group_memory_leaves_the_stops() {
    let mut k = Kit::new(1);
    let mut x = k.m.i32(1);
    for _ in 0..3 {
        let a = mine(&mut k, 0, x);
        let got = k.swap(0, a);
        x = both(&mut k, 0, got);
    }
    k.write(0, 1, x);
    k.m.terminate(0, Term::Ret);
    let swaps = std::mem::take(&mut k.swaps);
    let done = k.m.settle_swaps(&swaps, k.lds, Room { waves: 1, free: 8000, dwords: GROUP_DWORDS });
    // one pair of dwords: each swap but the last needs its second stop
    assert_eq!((done.after, done.dwords), (5, GROUP_DWORDS));
}

/// A random structured program: branches and loops both halves take together, on what they
/// swapped, with swaps, stops, reads and writes of the program's own thrown in.
struct Gen<'a> {
    k: &'a mut Kit,
    rng: u64,
    regs: Vec<V>,
    cur: usize,
    left: u32,
}

impl Gen<'_> {
    fn next(&mut self, n: u64) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) % n
    }

    fn reg(&mut self) -> usize {
        self.next(self.regs.len() as u64) as usize
    }

    fn code(&mut self, depth: u32) {
        for _ in 0..1 + self.next(5) {
            if self.left == 0 {
                return;
            }
            self.left -= 1;
            let (c, r, x) = (self.cur, self.reg(), self.reg());
            let x = self.regs[x];
            match self.next(12) {
                0..=3 => {
                    let a = mine(self.k, c, x);
                    let got = self.k.swap(c, a);
                    self.regs[r] = both(self.k, c, got);
                }
                4 => {
                    // two at once, as a first-lane read makes them
                    let (a, b) = (mine(self.k, c, x), self.regs[r]);
                    let b = mine(self.k, c, b);
                    let (p, q) = (self.k.swap(c, a), self.k.swap(c, b));
                    let (p, q) = (both(self.k, c, p), both(self.k, c, q));
                    self.regs[r] = self.k.m.bin(c, Bin::Xor, p, q);
                }
                5 => {
                    self.k.meet(c);
                }
                6 => {
                    let n = self.next(5) as u32;
                    self.k.write(c, n, x);
                }
                7 => {
                    let y = self.regs[r];
                    self.regs[r] = self.k.m.call(c, self.k.read, vec![x, y]);
                }
                8 | 9 if depth > 0 => self.branch(depth - 1),
                10 if depth > 0 => self.turns(depth - 1),
                _ => {
                    let y = self.regs[r];
                    self.regs[r] = self.k.m.bin(c, Bin::Add, x, y);
                }
            }
        }
    }

    fn branch(&mut self, depth: u32) {
        let i32t = self.k.m.int(32);
        let (then, other, join) = (self.k.m.new_block(), self.k.m.new_block(), self.k.m.new_block());
        let n = self.reg();
        let (one, zero) = (self.k.m.i32(1), self.k.m.i32(0));
        let bit = self.k.m.bin(self.cur, Bin::And, self.regs[n], one);
        let c = self.k.m.cmp(self.cur, pred::NE, bit, zero);
        self.k.m.terminate(self.cur, Term::CondBr(c, then, other));
        let before = self.regs.clone();
        self.cur = then;
        self.code(depth);
        let (yes, yes_end) = (std::mem::replace(&mut self.regs, before), self.cur);
        self.k.m.terminate(yes_end, Term::Br(join));
        self.cur = other;
        if self.next(2) == 0 {
            self.code(depth);
        }
        let no_end = self.cur;
        self.k.m.terminate(no_end, Term::Br(join));
        for (r, &y) in yes.iter().enumerate() {
            let p = self.k.m.phi(join, i32t);
            self.k.m.set_phi(p, vec![(y, yes_end), (self.regs[r], no_end)]);
            self.regs[r] = p;
        }
        self.cur = join;
    }

    fn turns(&mut self, depth: u32) {
        let i32t = self.k.m.int(32);
        let (head, exit) = (self.k.m.new_block(), self.k.m.new_block());
        let before = self.cur;
        self.k.m.terminate(before, Term::Br(head));
        let n = self.k.m.phi(head, i32t);
        let starts = self.regs.clone();
        let joins: Vec<V> = starts.iter().map(|_| self.k.m.phi(head, i32t)).collect();
        self.regs = joins.clone();
        self.cur = head;
        self.code(depth);
        let end = self.cur;
        let turns = 1 + self.next(4) as u32;
        let (zero, one, most) = (self.k.m.i32(0), self.k.m.i32(1), self.k.m.i32(turns));
        let more = self.k.m.bin(end, Bin::Add, n, one);
        let c = self.k.m.cmp(end, pred::IULT, more, most);
        self.k.m.terminate(end, Term::CondBr(c, head, exit));
        self.k.m.set_phi(n, vec![(zero, before), (more, end)]);
        for (k, &j) in joins.iter().enumerate() {
            self.k.m.set_phi(j, vec![(starts[k], before), (self.regs[k], end)]);
        }
        self.cur = exit;
    }
}

fn random_programs(seeds: std::ops::Range<u64>) {
    let (mut written, mut left) = (0, 0);
    for seed in seeds {
        let (done, _) = check(1, |k| {
            let regs: Vec<V> = (0..3).map(|n| k.m.i32(n * 17 + 1)).collect();
            let mut g = Gen { k, rng: seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1, regs, cur: 0, left: 24 };
            g.code(3);
            for r in 0..g.regs.len() {
                let (c, x) = (g.cur, g.regs[r]);
                g.k.write(c, 20 + r as u32, x);
            }
            let end = g.cur;
            g.k.m.terminate(end, Term::Ret);
        });
        written += done.before;
        left += done.after;
    }
    // (a floor well under what it does now, so that a pass that gives up is noticed)
    println!("{left} of {written} stops left");
    assert!(left * 100 < written * 62, "{left} of {written} stops left");
}

#[test]
fn random_programs_keep_their_results_and_their_order() {
    random_programs(1..400);
}

#[test]
fn more_random_programs_keep_their_results_and_their_order() {
    random_programs(400..800);
}

#[test]
fn yet_more_random_programs_keep_their_results_and_their_order() {
    random_programs(800..1200);
}

#[test]
fn random_groups_of_two_console_waves_keep_in_step() {
    for seed in 1..=300u64 {
        check(2, |k| {
            // (both waves take the same ways here: their registers start alike and swap alike,
            // but for what each wave's halves answer, so no branch reads a swapped value)
            let mut x = k.m.i32(seed as u32);
            for n in 0..4 {
                let a = mine(k, 0, x);
                let got = k.swap(0, a);
                x = both(k, 0, got);
                if seed >> n & 1 != 0 {
                    k.meet(0);
                }
                if seed >> (n + 4) & 1 != 0 {
                    k.write(0, n, x);
                }
            }
            k.write(0, 9, x);
            k.m.terminate(0, Term::Ret);
        });
    }
}

#[test]
fn a_wave_that_not_every_other_wave_follows_changes_nothing() {
    // One console wave of two leaves before the second swap: the group's stops then pair the
    // first wave's with others of the second's, so a swap not everyone makes keeps both.
    let mut k = Kit::new(2);
    let (one, two) = (k.m.i32(1), k.m.i32(2));
    let a = mine(&mut k, 0, one);
    let got = k.swap(0, a);
    let x = both(&mut k, 0, got);
    let (then, join) = (k.m.new_block(), k.m.new_block());
    let bit = k.m.bin(0, Bin::And, x, two);
    let zero = k.m.i32(0);
    let c = k.m.cmp(0, pred::NE, bit, zero);
    k.m.terminate(0, Term::CondBr(c, then, join));
    let a = mine(&mut k, then, x);
    let got = k.swap(then, a);
    let y = both(&mut k, then, got);
    k.write(then, 1, y);
    k.m.terminate(then, Term::Br(join));
    k.write(join, 2, x);
    k.m.terminate(join, Term::Ret);
    let done = k.settle();
    // the swap before the branch loses its second stop only if nothing meets it again: the
    // branch's own swap stays whole
    assert_eq!((done.before, done.after), (4, 3));
    let body = &k.m.blocks[then].body;
    assert_eq!(body.iter().filter(|&&i| k.m.is_stop(i)).count(), 2);
}

/// A console compute wave of 64: a view from a table, `v_readlane` of v0's lane 40 and of the
/// lane number at 7, a loop of four turns that counts the lanes under a sum (`s_bcnt1_i32_b64`
/// of a compare's mask), and a store of the sum per lane.
#[rustfmt::skip]
const LANES: [u32; 25] = [
    0xbe810380, // s_mov_b32 s1, 0
    0xf4080100, 0xfa000000, // s_load_dwordx4 s[4:7], s[0:1], null
    0xbf8c0000, // s_waitcnt 0
    0xd7650001, 0x000100c1, // v_mbcnt_lo_u32_b32 v1, -1, 0
    0xd7660001, 0x000202c1, // v_mbcnt_hi_u32_b32 v1, -1, v1
    0xd7600008, 0x00015100, // v_readlane_b32 s8, v0, 40
    0xd7600009, 0x00010f01, // v_readlane_b32 s9, v1, 7
    0xbe8b0384, // s_mov_b32 s11, 4
    0x7d880008, // v_cmp_gt_u32 vcc, s8, v0
    0xbe8a106a, // s_bcnt1_i32_b64 s10, vcc
    0x80080a08, // s_add_u32 s8, s8, s10
    0x808b810b, // s_sub_u32 s11, s11, 1
    0xbf07800b, // s_cmp_lg_u32 s11, 0
    0xbf85fffa, // s_cbranch_scc1 -6
    0x80080908, // s_add_u32 s8, s8, s9
    0x7e060208, // v_mov_b32 v3, s8
    0x34080082, // v_lshlrev_b32 v4, 2, v0
    0xe0701000, 0x80010304, // buffer_store_dword v3, v4, s[4:7], 0 offen
    0xbf810000, // s_endpgm
];

fn translated(threads: u32, wave32: bool) -> crate::emit::HostShader {
    use crate::native::{ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource};
    let table = RootType::Table;
    let native = NativeProgram {
        stage: HwStage::Cs,
        wave64: true,
        vgprs: 8,
        layout: vec![RootParam {
            root: table,
            table_offset_dwords: 0,
            sgprs: 1,
            base_register: 0,
            user_data: 0,
            slot: 0,
        }],
        used: vec![UsedResource {
            kind: ResourceType::Uav,
            root: table,
            table_offset_dwords: 0,
            lower_bound: 0,
            stride: 0,
            dwords: 4,
            user_data: 0,
            slot: 0,
        }],
        // one user SGPR; the group's id in s1 is not used
        io: StageIo::Cs(ComputeIo { rsrc2: 1 << 1, threads: [threads, 1, 1] }),
        code: LANES.iter().flat_map(|w| w.to_le_bytes()).collect(),
    };
    let raw = [0u8; 32];
    let c = crate::dxbc::Container { digest: [0; 16], version: (1, 0), size: raw.len(), parts: Vec::new(), raw: &raw };
    let before = crate::emit::lower::TEST_HOST_WAVE32.replace(Some(wave32));
    let done = std::panic::catch_unwind(|| {
        let p = crate::spill::build(&native).unwrap();
        crate::emit::translate_built(&c, &native, &p)
    });
    crate::emit::lower::TEST_HOST_WAVE32.set(before);
    done.unwrap().unwrap()
}

#[test]
fn a_translated_console_wave_stops_less_in_halves_and_never_whole() {
    let halves = translated(64, true);
    let [before, after] = halves.swap_stops;
    println!("{before} stops written, {after} left");
    if let Ok(to) = std::env::var("SWAPS_DUMP") {
        std::fs::write(to, &halves.dxil).unwrap();
    }
    assert!(before >= 6 && after < before, "{before} -> {after}");
    assert_eq!(translated(64, false).swap_stops, [0, 0]);
}

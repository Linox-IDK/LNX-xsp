//! One submission, from the title's lists to the card and back.

use super::*;

impl Host {
    /// Runs closed lists and waits for them, and with [`late`] for
    /// everything sent to the card before them, which is settled first.
    pub(crate) fn execute(&self, runs: &[&HostList]) {
        let _ = self.submit(runs, false, false, crate::queues::GRAPHICS, [0; 2]);
    }

    /// A queue's submission with [`late`]: the host lists `lists`, taken
    /// from the title's, go to the card in `order` on host queue `queue`
    /// (`crate::queues`), behind the flights whose fence values `after`
    /// names per host queue (the title's value waits before them met by
    /// those flights' bottom-of-pipe writes), and are not waited for.
    /// They join the line of flights and are settled, with the others in
    /// the air, at the next point where what they do can be observed
    /// ([`late`] lists those points); their host lists are reset and kept
    /// for reuse then, as a queue does for the lists it ran.
    pub(crate) fn execute_late(&self, lists: Vec<crate::list::Detached>, order: Vec<usize>, queue: usize, after: [u64; 2]) {
        if order.is_empty() {
            crate::list::recycle(lists, &order);
            return;
        }
        // The profiler's zones of what is done here around the submission.
        let _zones = crate::submitzones::enter(crate::submitzones::Place::Join);
        late_threads();
        let sent = {
            let runs: Vec<&HostList> = order.iter().map(|&i| lists[i].host()).collect();
            self.submit(&runs, true, false, queue, after)
        };
        let Some((submitted, sent)) = sent else {
            // (Not reached: a submission sent ahead always comes back.)
            crate::list::recycle(lists, &order);
            return;
        };
        // (Before the line's lock: the lists' own locks are not taken under it.)
        let effects = flight_effects(&sent, &lists, &order);
        let sent_lists = order.len();
        let most = join_line(sent, effects, lists, order, sent_lists) >= LATE_MOST;
        LATE_STATS[0].fetch_add(1, Ordering::Relaxed);
        RELAY_MOVED.notify_one();
        crate::submitzones::to(crate::submitzones::Place::Most);
        if most {
            // Until there are fewer, not until there are none.
            relay_wait(WHY_MOST, |line| line.lists < LATE_MOST);
        } else {
            LINE_MOVED.notify_one();
        }
        // (The lists of landed flights are reset by the lander, which each
        // landing wakes: not here, on the thread the frame waits for, nor
        // on the relay, whose landings every settle waits for.)
        drop(submitted);
    }

    /// Runs `f` with host queue `queue`, under `graphics_queue_lock` when it is the graphics
    /// queue and `LARP_GRAPHICS_QUEUE_LOCK=1` ([`with_graphics_lock_for`]).
    #[inline]
    pub(super) fn with_queue<R>(&self, queue: usize, f: impl FnOnce(&ID3D12CommandQueue) -> R) -> R {
        with_graphics_lock_for(&self.graphics_queue_lock, queue, || f(&self.queues[queue]))
    }

    /// Presents `swap_chain` under `graphics_queue_lock` (with `LARP_GRAPHICS_QUEUE_LOCK=1`):
    /// frame generation's pacer presents while the title's thread submits.
    pub(crate) fn present_swap_chain(&self, swap_chain: &IDXGISwapChain3) -> windows::core::HRESULT {
        with_graphics_lock_for(&self.graphics_queue_lock, crate::queues::GRAPHICS, || {
            // SAFETY: a swap chain of ours, made on the graphics queue.
            unsafe { swap_chain.Present(0, present_flags()) }
        })
    }

    /// Runs `list`, a closed list of frame generation's
    /// (`crate::dlssfg`), on the graphics queue, behind everything sent to
    /// it so far, and signals `fence` with `value` behind it. The list
    /// reads the texture the title presents and textures of the caller's
    /// own, and writes those and the swap chain's buffer: nothing a flight
    /// lands, so it is no flight and nothing settles for it.
    pub(crate) fn run_own(&self, list: &ID3D12GraphicsCommandList, fence: &ID3D12Fence, value: u64) -> windows::core::Result<()> {
        // `LARP_PRESENT_QUEUE=1`: frame generation's lists (the tags, its
        // inputs, the buffers it shows) go behind the last present.
        presentq::behind(self);
        // SAFETY: a closed list, our queue and the caller's fence.
        unsafe {
            let cmd: ID3D12CommandList = list.cast()?; self.with_queue(crate::queues::GRAPHICS, |q| q.ExecuteCommandLists(&[Some(cmd)]));
            self.with_queue(crate::queues::GRAPHICS, |q| q.Signal(fence, value))?;
        }
        self.card_sent(crate::queues::GRAPHICS);
        Ok(())
    }

    /// Sends `list`, a closed list of ours (the present's copy), as a
    /// flight ([`late`]): not waited for, settled with the
    /// others. The caller keeps the list and does not reset it before the
    /// submission whose number comes back has finished ([`FINISHED`]); 0 if
    /// it ran and was waited for after all.
    pub(super) fn execute_own(&self, list: &HostList) -> u64 {
        late_threads();
        let Some((submitted, sent)) = self.submit(&[list], true, true, crate::queues::GRAPHICS, [0; 2]) else {
            return 0;
        };
        let number = sent.number;
        let effects = flight_effects(&sent, &[], &[]);
        join_line(sent, effects, Vec::new(), Vec::new(), 1);
        LATE_STATS[0].fetch_add(1, Ordering::Relaxed);
        LINE_MOVED.notify_one();
        RELAY_MOVED.notify_one();
        drop(submitted);
        number
    }

    /// Waits until the thread that lands flights ([`relay_worker`]) has
    /// landed everything in the air ([`late`]) and nothing is being landed.
    /// Every point that settled the flights comes here, so each still sees
    /// title memory, fences and bottom-of-pipe values as after a settle.
    /// `submitted` is the submission lock's value (held by the caller; the
    /// landing thread never takes it); `why` one of the `WHY_` places.
    /// Nothing happens if nothing flies.
    pub(super) fn settle(&self, _submitted: &mut [u64; 2], why: usize) {
        if !late() {
            return;
        }
        let _zone = larp_tracy::zone!("settle: every flight landed", "why {why}");
        let _phase = crate::vmcalls::enter(crate::vmcalls::Phase::RelayWait);
        relay_wait(why, |line| line.line.is_empty() && !line.settling);
    }

    /// [`Host::execute`], or with `late` the first half of
    /// [`Host::execute_late`]: the lists are prepared and sent to host
    /// queue `queue` (the graphics queue without `late`), behind the flights
    /// `after` names, and what is to be done once they have run comes back
    /// with the submission lock still held.
    pub(super) fn submit<'a>(
        &'a self,
        runs: &[&HostList],
        late: bool,
        own: bool,
        queue: usize,
        after: [u64; 2],
    ) -> Option<(std::sync::MutexGuard<'a, [u64; 2]>, Sent)> {
        let queue = if late { queue } else { crate::queues::GRAPHICS };
        sendprep::begin();
        // Diagnostics, with the fed heap's check: the lists' host queue,
        // for its lines (`crate::heapfeed::Reads::check`).
        #[cfg(feature = "diagnostics")]
        let _fed = crate::heapfeed::Submitting::to(queue);
        // The profiler's zones of the stages from here to the return.
        let _zones = crate::submitzones::submission();
        #[cfg(feature = "diagnostics")]
        let called = std::time::Instant::now();
        #[cfg(feature = "diagnostics")]
        crate::copystat::submission_begins();
        // Diagnostics: the phases of the submission (`crate::vmcalls`).
        let _phase = crate::vmcalls::enter(crate::vmcalls::Phase::Begin);
        // One submission at a time from preparation to copy-back: snapshots
        // and the ranges shaders write are per host copy, not per submission.
        let mut submitted = self.submitted.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(feature = "diagnostics")]
        let locked = std::time::Instant::now();
        crate::submitzones::to(crate::submitzones::Place::Plan);
        let was_working = working(true);
        submitting(1, runs.len());
        self.wait_for_flights(runs, late, &mut submitted);
        crate::submitzones::to(crate::submitzones::Place::Sweep);
        tick();
        let_go(late && flying());
        crate::submitzones::to(crate::submitzones::Place::Begin);
        let behind = late && flying();
        // The slots that waited for a texture's host copy, before the
        // lists that may read them run.
        crate::descriptor::make_waiting();
        // The title's freed view slots whose lists have finished go back to its pool.
        crate::slotfree::send();
        let this_submission = STARTED.fetch_add(1, Ordering::AcqRel) + 1;
        let (floor, setup) = self.order_ahead(runs, queue, after, &submitted);
        // Uploads into title texture objects at the title's events
        // (`crate::texevents`, the video planes): on the queue ahead of
        // every list of this submission.
        self.object_send(this_submission);
        // The ranges shaders write are counted for it (with the relay).
        crate::shadow::preparing(this_submission);
        let started = std::time::Instant::now();
        #[cfg(feature = "diagnostics")]
        let (lock, before) = ((locked - called).as_micros() as u64, (started - locked).as_micros() as u64);
        #[cfg(feature = "diagnostics")]
        crate::copystat::add(crate::copystat::C::Submissions, 1);
        // The time a settle of flights takes inside this preparing: the
        // wait for the card and the copy-back have their own places on the
        // frame line (one run showed them twice, "preparing" 250 ms for 135).
        let mut settled = std::time::Duration::ZERO;
        self.ask_what_changed(runs, late, behind, &mut submitted, &mut settled);
        crate::vmcalls::set(crate::vmcalls::Phase::Refresh);
        // `LARP_COMPUTE_LIST_GATE` (`crate::computegate`): the layer's own
        // lists of a compute submission are compute lists (no split).
        let layer_compute = crate::computegate::gating() && queue == crate::queues::COMPUTE;
        let way = Way { number: this_submission, queue, late, own, layer_compute };
        let mut made = self.make_lists(runs, &way, &mut settled);
        crate::submitzones::to(crate::submitzones::Place::Snapshots);
        crate::watch::ask_once_end();
        crate::vmcalls::set(crate::vmcalls::Phase::Snapshot);
        // The snapshots of the ranges shaders may write, left for now
        // (`crate::shadow::take_snapshots`): the refreshes are done, the
        // lists have not gone to the card.
        {
            #[cfg(feature = "diagnostics")]
            let snapshots = std::time::Instant::now();
            crate::shadow::take_snapshots();
            #[cfg(feature = "diagnostics")]
            crate::copystat::add(crate::copystat::C::SnapshotUs, snapshots.elapsed().as_micros() as u64);
        }
        crate::vmcalls::set(crate::vmcalls::Phase::CardBefore);
        // Copies in the card's memory: what changed on their CPU side goes
        // up ahead of the lists, and a compare of what the shaders may
        // write follows them in the same submission.
        if late && self.card_results_low() {
            sendprep::blocked();
            let settling = std::time::Instant::now();
            self.settle(&mut submitted, WHY_MOST);
            settled += settling.elapsed();
        }
        self.copies_ahead(runs, this_submission);
        crate::submitzones::to(crate::submitzones::Place::CardBefore);
        let card = self.card_before(runs, late, layer_compute);
        if let Some(check) = card.as_ref().and_then(|c| c.check.clone()) {
            made.lists.push(Some(check));
        }
        self.sends_signal(&mut submitted, late);
        let prepared = std::time::Instant::now();
        // What the lists touch, kept with the flight for the other queue's
        // work while they may run; the lists behind the other queue's
        // flights they need. (Every signal of a host queue is made under the
        // submission lock: the next on `queue` is this submission's first.)
        let touch = late.then(|| Box::new(Touch::of(runs, card.as_ref(), &made.noted, submitted[queue])));
        if let Some(t) = &touch {
            if queue == crate::queues::GRAPHICS {
                self.graphics_lists(t, floor);
            } else {
                self.compute_lists(t, after[crate::queues::GRAPHICS], floor, setup);
            }
        }
        if late {
            let (marks, fence) = self.send_ahead(runs, &way, &mut made, &mut submitted);
            let back = declared_writes(runs);
            let closed = closed_ranges(runs);
            let (mut backs, mut writes) = (Vec::new(), Vec::new());
            for (list, &group) in runs.iter().zip(&made.groups_of) {
                let deferred = list.deferred();
                backs.extend(deferred.backs.iter().filter(|&&(_, _, [row, rows, _])| row > 0 && rows > 0).map(
                    |&(_, at, [row, rows, pitch])| {
                        let span = rows.saturating_sub(1).saturating_mul(pitch).saturating_add(row);
                        (at, at.saturating_add(span))
                    },
                ));
                // Each write counts from the signal behind its list's group.
                let mark = marks.get(group).copied().unwrap_or(fence);
                writes.extend(deferred.writes.iter().map(|&(at, what, bytes)| (at, what, bytes, mark)));
            }
            SUBMISSION_US[0].fetch_add((prepared - started).saturating_sub(settled).as_micros() as u64, Ordering::Relaxed);
            submitting(0, 0);
            #[cfg(feature = "diagnostics")]
            crate::copystat::submission_ends(lock, before);
            let sent = Sent {
                number: this_submission,
                queue,
                fence,
                card,
                back,
                closed,
                backs,
                writes,
                touch,
                layers: crate::cardzones::layers_sent(runs.len(), queue),
                sent_at: crate::cardzones::sent_at(),
            };
            working(was_working);
            return Some((submitted, sent));
        }
        self.send_and_wait(runs, this_submission, &made, &mut submitted);
        crate::cardzones::layers_unread();
        FINISHED.store(this_submission, Ordering::Release);
        let gpu = prepared.elapsed();
        SUBMISSION_US[0].fetch_add((prepared - started).as_micros() as u64, Ordering::Relaxed);
        SUBMISSION_US[1].fetch_add(gpu.as_micros() as u64, Ordering::Relaxed);
        self.check_card(runs, gpu);
        submitting(3, runs.len());
        self.give_back(runs, card, gpu, &mut submitted);
        submitting(0, 0);
        #[cfg(feature = "diagnostics")]
        crate::copystat::submission_ends(lock, before);
        // With the relay: nothing is in the air now, so no fetch still to
        // be merged is older than the sends to card copies so far, and
        // their notes can go.
        if crate::host::late() {
            crate::shadow::relay_fetched(*QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner()));
        }
        // What waited for this submission goes once the submission lock is
        // let go (the drops need no lock of ours, and no other submission
        // need wait for them), and still before the caller hears that the
        // submission is done.
        drop(submitted);
        bury(this_submission);
        working(was_working);
        None
    }

    /// The first step of [`Host::submit`]. Flights in the air ([`late`]): a submission that is
    /// waited for settles them first, one sent ahead only if preparing it reads what they write.
    fn wait_for_flights(&self, runs: &[&HostList], late: bool, submitted: &mut [u64; 2]) {
        if late {
            plan_card_order(runs);
        } else {
            PLANNED.with(|p| p.borrow_mut().clear());
        }
        crate::submitzones::to(crate::submitzones::Place::Blocked);
        if !late {
            self.settle(submitted, WHY_SYNC);
        } else if let Some(why) = late_blocked(runs) {
            sendprep::blocked();
            if why == WHY_READ {
                #[cfg(feature = "diagnostics")]
                let read_settle = ReadSettle::begin(runs);
                // Only until the flights that may write what is read have
                // landed: their copy-back's end, not the card's other work.
                relay_wait(why, |line| blocked_by(&line.written, &line.by_copy, runs, false).is_none());
                #[cfg(feature = "diagnostics")]
                read_settle.end();
            } else {
                self.settle(submitted, why);
            }
        }
    }

    /// The submission on host queue `queue` goes behind what the title's waits (`after`) and its
    /// setup lists ask for. Comes back with the value [`Host::title_ordered`] gives, and whether
    /// one of the lists is a setup list.
    fn order_ahead(&self, runs: &[&HostList], queue: usize, after: [u64; 2], submitted: &[u64; 2]) -> (u64, bool) {
        // The graphics queue's work of this submission (its sends, and its
        // lists if they run there) goes behind a compute flight the title's
        // value waits before it wait for. Otherwise it waits for compute
        // flights only where a send or the lists touch what they touch
        // ([`Host::graphics_send`], [`Host::graphics_lists`]). Compute
        // lists go behind the graphics queue's work they need, and no more
        // ([`Host::compute_lists`]).
        if queue == crate::queues::GRAPHICS {
            self.order(crate::queues::GRAPHICS, after[crate::queues::COMPUTE], crate::queues::WHY_TITLE);
        }
        let floor = self.title_ordered(queue, after);
        crate::queues::submitted(queue);
        // A title list with a wait for earlier work (its setup lists): the
        // submission goes behind everything submitted before it on both
        // host queues (on the compute queue at [`Host::compute_lists`]); on
        // its own queue the wait is the list's, recorded anew where the
        // list was submitted before with no reset ([`Host::sync_list`]).
        let setup = runs.iter().any(|r| r.repeat().syncs);
        for r in runs {
            let repeat = r.repeat();
            if repeat.again {
                crate::queues::repeated(queue, repeat.syncs, repeat.worked);
            }
        }
        if setup && queue == crate::queues::GRAPHICS {
            self.order(crate::queues::GRAPHICS, submitted[crate::queues::COMPUTE], crate::queues::WHY_SETUP);
        }
        (floor, setup)
    }

    /// One write-watch asking for everything the submission refreshes
    /// (`crate::watch::ask_once`): per copy, the span of its refreshed
    /// ranges.
    /// What is waited for on the way counts into `settled`.
    fn ask_what_changed(
        &self,
        runs: &[&HostList],
        late: bool,
        behind: bool,
        submitted: &mut [u64; 2],
        settled: &mut std::time::Duration,
    ) {
        crate::submitzones::to(crate::submitzones::Place::AskOnce);
        crate::vmcalls::set(crate::vmcalls::Phase::AskOnce);
        let mut spans: FastMap<usize, (usize, usize)> = FastMap::default();
        let mut widen = |shadow: &std::sync::Arc<crate::shadow::Shadow>, from: usize, to: usize| {
            if !shadow.unwatched() {
                let span = spans.entry(std::sync::Arc::as_ptr(shadow) as usize).or_insert((from, to));
                *span = (span.0.min(from), span.1.max(to));
            }
        };
        for list in runs {
            for step in &list.deferred().copies {
                if let Step::Refresh(shadow, address, len, _) = step {
                    widen(shadow, *address, *address + *len);
                }
            }
        }
        // The sources of steps done on the card ([`copy_late`],
        // [`refresh_late`]): whether the title wrote them under the
        // flights' writes is told by this asking.
        PLANNED.with(|p| {
            for planned in p.borrow().values() {
                match planned {
                    Planned::Copy(source, _, src, len, _) => widen(source, *src, *src + *len),
                    Planned::Refresh(pieces) => pieces.iter().for_each(|(shadow, from, to)| widen(shadow, *from, *to)),
                    Planned::Fill(shadow, _, _, _, _, from, to) => widen(shadow, *from, *to),
                    Planned::Wait(..) => {}
                }
            }
        });
        let ranges: Vec<(usize, usize)> = spans.into_values().collect();
        crate::watch::ask_once(&ranges);
        // Steps planned for the card whose source the title wrote under
        // the flights' writes: off the plan, and if that blocks the
        // submission now, the wait it would have had before its steps
        // (only for the flights that write what it reads), and the
        // asking again (the landing wrote title memory).
        if late && recheck_plan() && late_blocked(runs) == Some(WHY_READ) {
            sendprep::blocked();
            let settling = std::time::Instant::now();
            {
                let _phase = crate::vmcalls::enter(crate::vmcalls::Phase::RelayWait);
                relay_wait(WHY_READ, |line| blocked_by(&line.written, &line.by_copy, runs, false).is_none());
            }
            let waited = settling.elapsed();
            CARD_ORDER[7].fetch_add(waited.as_micros() as u64, Ordering::Relaxed);
            *settled += waited;
            crate::watch::ask_once(&ranges);
        }
        // Behind flights: the title wrote memory that a flight's shaders
        // may write too, and this submission refreshes it. The flights
        // are settled, and the asking made again: the copy-back wrote
        // title memory, which other copies of it must see.
        if behind && stale_under_flights(runs) {
            sendprep::blocked();
            let settling = std::time::Instant::now();
            self.settle(submitted, WHY_STALE);
            *settled += settling.elapsed();
            crate::watch::ask_once(&ranges);
        }
    }

    /// The host lists of the submission, in the order the card runs them: per title list what it
    /// left to be done first ([`HostList::run_deferred`]), then the layer's own lists ahead of it,
    /// then the list.
    fn make_lists(&self, runs: &[&HostList], way: &Way, settled: &mut std::time::Duration) -> Made {
        let &Way { number, queue, late, own, layer_compute } = way;
        let layer_kind = if layer_compute { crate::allocators::COMPUTE } else { crate::allocators::DIRECT };
        let mut made = Made::for_runs(runs.len());
        let mut batch = Batch::default();
        // Fills to be done on the CPU once the flights that write their bytes have landed
        // ([`fill_late`]), by the list they are of.
        let fills: Vec<(usize, usize, usize)> = PLANNED.with(|p| {
            let waits = |planned: &Planned| match *planned {
                Planned::Wait(list, from, to) => Some((list, from, to)),
                _ => None,
            };
            p.borrow().values().filter_map(waits).collect()
        });
        for (i, list) in runs.iter().enumerate() {
            crate::submitzones::to(crate::submitzones::Place::Steps);
            // Waited for here, with no list's steps under way.
            *settled += wait_for_fills(&fills, i);
            list.run_deferred(&mut batch);
            sendprep::prepared();
            crate::submitzones::to(crate::submitzones::Place::Preludes);
            made.firsts.push(made.lists.len());
            let repeat = list.repeat();
            if repeat.again
                && repeat.syncs
                && let Some(sync) = self.sync_list(number, layer_kind)
            {
                if layer_kind == crate::allocators::COMPUTE {
                    crate::computegate::layer_list(true);
                }
                made.lists.push(Some(sync));
            }
            if let Some(prelude) = list.prelude(&mut made.noted) {
                made.lists.push(Some(prelude));
            }
            crate::cardzones::layers_before(i, queue);
            // A list given back with nothing recorded since (that of a
            // title list submitted again with no reset) is not run: its
            // allocator may have been reset since.
            if list.released() {
                crate::allocators::skipped();
            } else {
                #[cfg(feature = "diagnostics")]
                if list.untouched() {
                    crate::allocators::sent_untouched();
                }
                // Its title barriers run, in this order: the layouts they
                // leave are the textures' from here.
                list.layouts_submitted();
                // `LARP_RT_BUILD_QUEUE=compute`: structure builds launched
                // here, and a wait for them, right before the list (behind
                // its prelude).
                if let Some(b) = list.rt_boundary_now() {
                    made.rt_at.push((made.lists.len(), b));
                }
                made.lists.push(list.list.cast().ok());
            }
            // A list that ends at a bottom-of-pipe value write a queue may
            // wait for ends a group: the fence is signalled behind it, and
            // the write counts from there, not from the end of the flight.
            made.groups_of.push(made.ends.len());
            if late && list.ends_at_write() {
                made.ends.push(made.lists.len());
            }
        }
        // Copies of the textures the title reads by raw address
        // (`crate::copyback`), behind the lists that wrote them; every
        // host texture's layouts are as the lists leave them.
        if !own && let Some(behind) = crate::copyback::behind(self, runs, number, &mut made.noted.moves) {
            made.lists.push(Some(behind));
        }
        crate::submitzones::to(crate::submitzones::Place::Flush);
        batch.flush();
        made
    }

    /// What goes to the card ahead of the submission's lists.
    fn copies_ahead(&self, runs: &[&HostList], number: u64) {
        // The pieces' uploads (`crate::pieces`): ahead of everything of
        // this submission.
        crate::submitzones::to(crate::submitzones::Place::PiecesSend);
        self.pieces_send(number);
        // Textures of the title's events (`crate::texevents`): their copies
        // ahead of this submission's lists, then the slots the events wrote.
        crate::submitzones::to(crate::submitzones::Place::TextureSend);
        self.texture_send(number);
        // Buffer objects (`crate::bufobj`, diagnostics): the lists that used
        // one while a write lock on it was open, against the lock now; and
        // the check's sweep, once a frame.
        // An object a list used under an open write lock: the title wrote
        // the bytes the list reads before it recorded the use, and the
        // close that would send them up has not come or comes later. Its
        // bytes as they are now go up ahead of this submission, as the
        // console's GPU reads them when the list runs.
        for l in runs.iter() {
            // Diagnostics: the list's uses of textures against the title's
            // barriers, in the order of submission.
            #[cfg(feature = "diagnostics")]
            crate::barriers::submitted(l);
            let used = l.take_open_uses();
            for object in used.iter().filter(|o| o.in_class()) {
                crate::bufobj::lock_event(object);
                if matches!(crate::shadow::object_written(object), crate::bufobj::Closed::Sent) {
                    crate::bufobj::sent_at_submission(object.len as u64);
                }
            }
            #[cfg(feature = "diagnostics")]
            if !used.is_empty() {
                crate::bufobj::submitting(used);
            }
        }
        #[cfg(feature = "diagnostics")]
        crate::bufobj::check::sweep();
        // Taken buffers' and buffer objects' bytes
        // (`crate::shadow::owned_sends`): up ahead of everything.
        crate::submitzones::to(crate::submitzones::Place::SmallSend);
        if crate::shadow::owned_sends_waiting() {
            self.small_send(number);
        }
        // The fed heap's copies (`crate::heapfeed`), whichever threads
        // queued them: to the copy queue, and this submission's lists behind
        // them where they are sent ([`Host::behind_copies`]).
        crate::submitzones::to(crate::submitzones::Place::FeedSend);
        if crate::heapfeed::queued() {
            crate::heapfeed::send(self, number);
        }
        // Tile mappings of reserved buffers (`crate::sparse`): the memory of
        // what the lists of this submission and later ones use, on the
        // graphics queue ahead of them.
        crate::submitzones::to(crate::submitzones::Place::SparseSend);
        crate::sparse::send(self);
    }

    /// Sends the lists of a submission that is not waited for: per group of them the value of the
    /// queue's fence behind it, and the value behind them all.
    fn send_ahead(&self, runs: &[&HostList], way: &Way, made: &mut Made, submitted: &mut [u64; 2]) -> (Vec<u64>, u64) {
        let (queue, Made { lists, ends, rt_at, .. }) = (way.queue, made);
        crate::submitzones::to(crate::submitzones::Place::Execute);
        let signalled = crate::submitzones::host(|| {
            // The compute queue's lists and the relay's fetch go to the
            // queues one at a time ([`Host::behind_fetch`]).
            let _order = (queue == crate::queues::COMPUTE).then(|| {
                let order = QUEUE_ORDER.lock().unwrap_or_else(|e| e.into_inner());
                self.behind_fetch();
                order
            });
            // A group that would end with the submission's last list
            // is the submission itself.
            ends.retain(|&end| end < lists.len());
            // Behind every copy the copy queue was sent so far, whichever
            // thread queued it: the lists may read what any of them
            // copies.
            self.behind_copies(queue);
            if rt_at.is_empty() {
                self.send_groups(submitted, queue, lists, ends)
            } else {
                self.send_groups_rt(submitted, queue, lists, ends, rt_at)
            }
        });
        self.card_sent(queue);
        crate::submitzones::to(crate::submitzones::Place::After);
        let sent = match signalled {
            Ok(sent) => sent,
            Err(e) => fail(format_args!("a submission sent ahead could not be followed by a signal ({e})")),
        };
        sendprep::sent(queue, sent.1, runs);
        sent
    }

    /// Sends the lists of a submission that is waited for, and waits until the card has run them.
    fn send_and_wait(&self, runs: &[&HostList], number: u64, made: &Made, submitted: &mut [u64; 2]) {
        let Made { lists, rt_at, .. } = made;
        // Diagnostics: each list on its own, timed (`LARP_GPU_TIMING`).
        #[cfg(feature = "diagnostics")]
        let groups: Vec<&[Option<ID3D12CommandList>]> = if timing() {
            made.firsts
                .iter()
                .zip(made.firsts.iter().skip(1).chain([&lists.len()]))
                .map(|(&a, &b)| &lists[a..b])
                .collect()
        } else {
            vec![&lists[..]]
        };
        #[cfg(not(feature = "diagnostics"))]
        let groups = [&lists[..]];
        crate::submitzones::to(crate::submitzones::Place::Sync);
        submitting(2, runs.len());
        crate::vmcalls::set(crate::vmcalls::Phase::Card);
        // Behind every copy the copy queue was sent so far, as above.
        self.behind_copies(crate::queues::GRAPHICS);
        // `LARP_RT_BUILD_QUEUE=compute` (not reached: the mode needs submissions sent
        // ahead): launches behind the whole submission, its waits not placed (counted).
        if !rt_at.is_empty() {
            let behind = submitted[crate::queues::GRAPHICS] + groups.len() as u64;
            crate::rt::buildq::sync_sent(&self.fences[crate::queues::GRAPHICS], behind, rt_at);
        }
        for (i, group) in groups.iter().enumerate() {
            let _zone = larp_tracy::zone!("synchronous submission: run and wait");
            let started = std::time::Instant::now();
            // SAFETY: closed lists; the fence and event are ours.
            unsafe {
                let waited = self.send_lists(submitted, crate::queues::GRAPHICS, group).and_then(|value| {
                    self.card_sent(crate::queues::GRAPHICS);
                    self.fences[crate::queues::GRAPHICS].SetEventOnCompletion(value, self.event)
                });
                match waited {
                    Ok(()) => {
                        #[cfg(feature = "diagnostics")]
                        let held = if timing() { &runs[i..=i] } else { runs };
                        #[cfg(not(feature = "diagnostics"))]
                        let held = runs;
                        self.wait_for_card(held, number, started);
                    }
                    // Not sent, or sent and not waited for: what follows
                    // counts this submission finished, and what it retired
                    // is freed on that count, under lists that may run.
                    Err(e) => fail(format_args!("a synchronous submission could not be sent and waited for ({e})")),
                }
            }
            // With timing on each group is one of `runs` (and the compare
            // of copies in the card's memory, with the last): every
            // command's time on the card goes to the sums by pipeline.
            #[cfg(feature = "diagnostics")]
            if timing() {
                // SAFETY: a plain query.
                let frequency = unsafe { self.queues[crate::queues::GRAPHICS].GetTimestampFrequency() }.unwrap_or(1);
                let mut timed = 0.0;
                for (ms, op) in runs[i].slowest(frequency, usize::MAX) {
                    timed += ms;
                    crate::copystat::command_took(&op, ms);
                }
                // What the wait took past the timed commands.
                use crate::copystat::C;
                let outside = (started.elapsed().as_secs_f64() * 1e3 - timed).max(0.0);
                crate::copystat::add(C::TimedGroups, 1);
                crate::copystat::add(if i == 0 { C::TimedOutsideFirstUs } else { C::TimedOutsideUs }, (outside * 1e3) as u64);
                let notes = runs[i].notes.lock().unwrap_or_else(|e| e.into_inner()).len();
                crate::copystat::add(C::UntimedCommands, notes.saturating_sub(STAMPS as usize - 1) as u64);
            }
            // A submission of one list was never named here (`groups.len()
            // > 1` was the test): the two 50 ms lists of the gameplay
            // frame, each a submission of its own, printed nothing.
            #[cfg(feature = "diagnostics")]
            if timing() && started.elapsed() > std::time::Duration::from_millis(50) {
                // SAFETY: a plain query.
                let frequency = unsafe { self.queues[crate::queues::GRAPHICS].GetTimestampFrequency() }.unwrap_or(1);
                let commands = runs[i].notes.lock().unwrap_or_else(|e| e.into_inner()).len();
                tracing::debug!(ms = started.elapsed().as_millis(), commands, "host lists: a slow one (timing run)");
                for (ms, op) in runs[i].slowest(frequency, 6) {
                    tracing::debug!("  slow list command, {ms:.1} ms: {op}");
                }
            }
            let _ = (i, started);
        }
    }

    /// Waits for the card to reach the value [`Host::send_and_wait`] asked the event for: `held`
    /// are the lists it runs, `started` when they were sent.
    #[cfg_attr(not(feature = "diagnostics"), allow(unused_variables))]
    fn wait_for_card(&self, held: &[&HostList], number: u64, started: std::time::Instant) {
        working(false);
        #[cfg(feature = "diagnostics")]
        let _waiting = crate::submitzones::within(crate::submitzones::Kind::Landings);
        // A submission the card has not finished in 5 s is
        // named with what it holds, then waited for as
        // before: a title that waits on it gives up
        // (the title's watchdog after about 30 s)
        // and nothing said which lists were on the card.
        #[cfg(feature = "diagnostics")]
        // SAFETY: an event of ours.
        if unsafe { WaitForSingleObject(self.event, 5000) } == windows::Win32::Foundation::WAIT_TIMEOUT {
            tracing::warn!(lists = held.len(), submission = number, "host submission: not finished after 5 s; its lists follow");
            for (n, run) in held.iter().enumerate() {
                let pipelines = run.pipelines.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let notes = run.notes.lock().unwrap_or_else(|e| e.into_inner());
                tracing::warn!("  unfinished list {n}: {} commands, pipelines {pipelines:?}", notes.len());
                // (all of them: the one the card stopped in may be the
                // list's first, as vkd3d-proton's breadcrumbs showed)
                for note in notes.iter().take(400) {
                    tracing::warn!("  unfinished list {n} command: {}", note.0.chars().take(6000).collect::<String>());
                }
            }
            wait_long(self.event, "a host submission");
            tracing::warn!(ms = started.elapsed().as_millis(), submission = number, "host submission: finished after all");
        }
        // The submission lock stays held through this wait:
        // it covers the submission up to its copy-back
        // (snapshots and declared ranges are per host copy).
        // With `LARP_CARD_WAIT=1` a removed device ends the
        // wait, and the removal check below ends the run.
        #[cfg(not(feature = "diagnostics"))]
        {
            let _waiting = crate::submitzones::within(crate::submitzones::Kind::Landings);
            let _timed = crate::stallstacks::card_wait(); // `LARP_STALL_STACKS`: card_wait_*_ms
            let _stutter = crate::stutters::wait(crate::stutters::Wait::Card);
            if cardwait::mode() == 0 {
                // SAFETY: an event of ours.
                unsafe { WaitForSingleObject(self.event, INFINITE) };
            } else {
                let _ = cardwait::wait(self.event, "a synchronous submission");
            }
        }
        stood(started);
        working(true);
    }

    /// After a submission that was waited for `gpu` long: a slow one is named, a lost device ends
    /// the run.
    fn check_card(&self, runs: &[&HostList], gpu: std::time::Duration) {
        #[cfg(feature = "diagnostics")]
        crate::copystat::card_waited(gpu.as_micros() as u64, || {
            let pipelines = pipelines_of(runs);
            let text = format!("{} lists, pipelines {pipelines:?}", runs.len());
            text.chars().take(1200).collect()
        });
        // The host resets a device whose submission runs for about 2 s.
        if gpu > std::time::Duration::from_millis(250) {
            let pipelines = pipelines_of(runs);
            tracing::warn!(ms = gpu.as_millis(), lists = runs.len(), ?pipelines, "host submission: slow, over 250 ms");
        }
        // SAFETY: a plain query.
        if unsafe { self.device.GetDeviceRemovedReason() }.is_err() {
            crate::pipeline::device_removed();
            // Flights sent ahead were settled before this submission was
            // sent: the card stood in one of these lists.
            for (n, run) in runs.iter().enumerate() {
                let pipelines = run.pipelines.lock().unwrap_or_else(|e| e.into_inner()).clone();
                tracing::error!("the submission at the removal, list {n} of {}: pipelines {pipelines:?}", runs.len());
            }
            fail(format_args!(
                "host GPU device removed after a submission of {} lists{}{}",
                runs.len(),
                self.removal_data(runs),
                last_notes(runs)
            ));
        }
    }

    /// What a submission that has run hands to the title: the bytes its shaders wrote, its read
    /// backs, and the values written at the bottom of the pipe.
    fn give_back(&self, runs: &[&HostList], card: Option<CardPlan>, gpu: std::time::Duration, submitted: &mut [u64; 2]) {
        #[cfg(not(feature = "diagnostics"))]
        let _ = gpu;
        crate::vmcalls::set(crate::vmcalls::Phase::Back);
        // What shaders wrote goes back before the bottom-of-pipe writes,
        // which tell the title the GPU is done; each range once per
        // submission, however many dispatches declared it (the world's
        // passes declare the same big ranges dozens of times).
        let copying = std::time::Instant::now();
        // For copies in the card's memory the compare has run there: the
        // pieces that differ are fetched and merged.
        if let Some(card) = &card {
            self.card_back(card, submitted, &mut std::collections::HashSet::new());
        }
        let back = declared_writes(runs);
        hand_back(&back);
        if let Some(card) = card {
            self.card_done(card);
        }
        #[cfg(feature = "diagnostics")]
        if !back.is_empty() {
            crate::copystat::add(crate::copystat::C::BackSubmissions, 1);
        }
        // Nothing of this submission goes back to the title: no range of
        // shader writes, no value written when it is done. The wait for
        // such a one is only for order and for what the card still holds.
        #[cfg(feature = "diagnostics")]
        if back.is_empty() && runs.iter().all(|l| l.deferred().writes.is_empty()) {
            use crate::copystat::{C, add};
            add(C::NothingBack, 1);
            add(C::NothingBackUs, gpu.as_micros() as u64);
        }
        COPY_BACK[0].fetch_add(copying.elapsed().as_micros() as u64, Ordering::Relaxed);
        for list in runs {
            // Read backs first: a value written at the bottom of the pipe
            // may be what tells the title that they are there.
            read_backs(list);
            for &(at, what, bytes) in &list.deferred().writes {
                what.write(at as *mut u8, bytes);
            }
        }
        self.log_messages();
    }
}

/// Which submission [`Host::submit`] has under way, for its steps.
struct Way {
    number: u64,
    queue: usize,
    /// Sent ahead ([`late`]), and a list of the layer's own ([`Host::execute_own`]).
    late: bool,
    own: bool,
    /// The layer's own lists in it are compute lists (`crate::computegate`).
    layer_compute: bool,
}

/// The host lists of a submission ([`Host::make_lists`]).
struct Made {
    lists: Vec<Option<ID3D12CommandList>>,
    /// Where each run's lists start in `lists`.
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    firsts: Vec<usize>,
    noted: PreludeNotes,
    /// Where groups of `lists` end ([`Host::send_groups`]), and per run
    /// the group its list is in.
    ends: Vec<usize>,
    groups_of: Vec<usize>,
    /// `LARP_RT_BUILD_QUEUE=compute` (`crate::rt::buildq`): places in
    /// `lists` with launches of structure builds or a wait for them.
    rt_at: Vec<(usize, crate::rt::buildq::Boundary)>,
}

impl Made {
    fn for_runs(runs: usize) -> Made {
        Made {
            lists: Vec::with_capacity(2 * runs),
            firsts: Vec::with_capacity(runs),
            noted: PreludeNotes::default(),
            ends: Vec::new(),
            groups_of: Vec::with_capacity(runs),
            rt_at: Vec::new(),
        }
    }
}

/// The sweep of [`Host::submit`]. Before the submission counts as started: what the sweep lets go
/// of is named by no list, and nothing runs now (`behind` flights the sweep waits for a submission
/// that finds none in the air: there is one at every present).
fn let_go(behind: bool) {
    static SWEPT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let sweep_mode = sweepfree::mode();
    if sweep_mode == sweepfree::LIVE {
        // `LARP_SWEEP=1`: no settle; what the sweep lets go waits for the submissions started now to finish.
        sweepfree::live_sweep();
        SWEPT.store(now_ms(), Ordering::Relaxed);
    } else if !behind || now_ms() > SWEPT.load(Ordering::Relaxed) + SWEEP_SETTLE_MS {
        // GIMZZY: no settle (it waited for every flight, a hitch every few seconds): what the
        // sweep lets go is retired (`retire`), and dropped only when the submissions in the air
        // have finished, so it is safe with flights still running.
        sweep();
        SWEPT.store(now_ms(), Ordering::Relaxed);
    }
    if sweep_mode != sweepfree::OFF {
        sweepfree::line_due();
    }
}

/// Waits for the flights that write bytes list `list` fills on the CPU (`fills`: list, from, to);
/// how long that took.
fn wait_for_fills(fills: &[(usize, usize, usize)], list: usize) -> std::time::Duration {
    let of_list = || fills.iter().filter(|f| f.0 == list);
    let met = |line: &Line| of_list().any(|&(_, from, to)| touches(&line.written, from, to));
    if of_list().next().is_none() || !met(&line()) {
        return std::time::Duration::ZERO;
    }
    sendprep::blocked();
    let waiting = std::time::Instant::now();
    {
        let _phase = crate::vmcalls::enter(crate::vmcalls::Phase::RelayWait);
        relay_wait(WHY_READ, |line| !met(line));
    }
    let waited = waiting.elapsed();
    FILL_LATE[1].fetch_add(1, Ordering::Relaxed);
    FILL_LATE[2].fetch_add(waited.as_micros() as u64, Ordering::Relaxed);
    waited
}

/// The pipelines of the lists of `runs`, by name.
fn pipelines_of(runs: &[&HostList]) -> std::collections::BTreeSet<String> {
    runs.iter().flat_map(|l| l.pipelines.lock().unwrap_or_else(|e| e.into_inner()).clone()).collect()
}

/// Puts a submission that was sent into the line of flights ([`Late`]), with `lists` in `order`
/// if they are the title's; `count` of its lists are in the air until it lands. How many are now.
fn join_line(sent: Sent, effects: bool, lists: Vec<crate::list::Detached>, order: Vec<usize>, count: usize) -> usize {
    let mut line = line();
    let Line { line: items, written, by_copy, lists: flying, .. } = &mut *line;
    join_ranges(
        written,
        sent.back
            .iter()
            .flat_map(|(_, ranges)| ranges.iter().copied())
            .chain(sent.backs.iter().copied())
            .chain(closed_in_line(&sent.closed).map(|(_, a, b)| (a, b))),
    );
    join_copy_ranges(
        by_copy,
        sent.back
            .iter()
            .flat_map(|(shadow, ranges)| {
                let owner = std::sync::Arc::as_ptr(shadow) as usize;
                ranges.iter().map(move |&(a, b)| (owner, a, b))
            })
            .chain(sent.backs.iter().map(|&(a, b)| (0, a, b)))
            .chain(closed_in_line(&sent.closed)),
    );
    in_air_changed(written, by_copy);
    *flying += count;
    items.push(Late::Run(Flight {
        effects,
        number: sent.number,
        queue: sent.queue,
        fence: sent.fence,
        lists,
        order,
        card: sent.card,
        back: sent.back,
        closed: sent.closed,
        backs: sent.backs,
        touch: sent.touch,
        layers: sent.layers,
        sent_at: sent.sent_at,
    }));
    items.extend(sent.writes.into_iter().map(|(at, what, bytes, mark)| Late::Write(at, what, bytes, mark)));
    *flying
}

/// A submission on a real device, both ways it can go. (Software ones do: Mesa's lavapipe under
/// vkd3d-proton.) Run with `--ignored a_submission`.
#[cfg(test)]
mod device_tests {
    use super::*;
    use crate::queue::Written;

    const BYTES: usize = 64 << 10;

    struct Kept(#[allow(dead_code)] ID3D12Resource);
    // SAFETY: D3D12 resources are free-threaded.
    unsafe impl Send for Kept {}

    /// A list that carries `from` over the card to `to` and then writes `value` at `told`: the
    /// CPU's copy in at the submission (by way of `through`, a copy within title memory, if it is
    /// not empty), the card's, and the CPU's copy back when it has run.
    fn carry(host: &Host, from: &[u8], through: &mut [u8], to: &mut [u8], value: u64, told: &mut u64) -> HostList {
        let list = host.new_list().expect("a list");
        let (up, mapped) = host.upload_buffer(Pool::Copies, BYTES as u64).expect("an upload buffer");
        let down = host.read_back_buffer(Pool::Copies, BYTES as u64).expect("a read-back buffer");
        let from = if through.is_empty() {
            from
        } else {
            list.defer_copy(through.as_mut_ptr(), from.as_ptr(), BYTES, StepFrom::CopyRegion);
            through
        };
        list.defer_fill(mapped, from.as_ptr(), BYTES, StepFrom::FillUpload);
        // SAFETY: an open list and two live buffers of `BYTES`.
        unsafe { list.list.CopyBufferRegion(&down, 0, &up, 0, BYTES as u64) };
        list.hold(Box::new(Kept(up)));
        // Rows of 256 bytes, tight on both sides.
        list.defer_read_back(down, to.as_mut_ptr(), [256, BYTES / 256, 256]);
        list.defer_write((&raw mut *told).cast(), Written::Value(value), 8);
        list.end_at_write();
        list.close();
        list
    }

    fn pattern(seed: usize) -> Vec<u8> {
        (0..BYTES).map(|i| (i.wrapping_mul(2 * seed + 1) >> 3) as u8 ^ seed as u8).collect()
    }

    #[test]
    #[ignore = "needs a D3D12 device with enhanced barriers"]
    fn a_submission_hands_back_what_its_lists_made() {
        let host = host().unwrap_or_else(|| panic!("no device: {:?}", create().err()));
        let mut told = [0u64; 3];
        let [first, second, third] = &mut told;

        // Waited for: all there when the call returns.
        let (from, mut to) = (pattern(1), vec![0; BYTES]);
        host.execute(&[&carry(host, &from, &mut [], &mut to, 11, first)]);
        assert!(from == to && *first == 11, "waited for");
        assert_eq!(FINISHED.load(Ordering::Acquire), STARTED.load(Ordering::Acquire));

        // A list of the layer's own, sent ahead: the caller keeps it, so only its value lands.
        let (from, mut to) = (pattern(2), vec![0; BYTES]);
        let list = carry(host, &from, &mut [], &mut to, 22, second);
        assert_ne!(host.execute_own(&list), 0);
        settle_now(WHY_VALUE);
        assert_eq!(*second, 22, "the layer's own");
        list.release();

        // Sent ahead on both queues: each of the chain reads what the one before it hands back,
        // which is not there yet when it is sent. Two lists a submission, the second first.
        let mut chain: Vec<Vec<u8>> = (0..41).map(|_| vec![0; BYTES]).collect();
        let mut values = vec![0u64; 40];
        let mut within: Vec<Vec<u8>> = (0..20).map(|i| vec![0; BYTES * (i % 2)]).collect();
        for round in 0..3 {
            chain[0] = pattern(3 + round);
            for i in 0..20 {
                let [a, b, c] = chain.get_disjoint_mut([2 * i, 2 * i + 1, 2 * i + 2]).unwrap();
                let [one, two] = values.get_disjoint_mut([2 * i, 2 * i + 1]).unwrap();
                let (value, mid) = ((100 * round + i) as u64, &mut within[i][..]);
                let lists = vec![carry(host, a, &mut [], b, value, one), carry(host, a, mid, c, value + 1, two)];
                let lists = lists.into_iter().map(crate::list::Detached::alone).collect();
                let queue = if i % 3 == 1 { crate::queues::COMPUTE } else { crate::queues::GRAPHICS };
                host.execute_late(lists, vec![1, 0], queue, [0; 2]);
            }
            settle_now(WHY_VALUE);
            assert!(chain.iter().all(|c| *c == chain[0]), "sent ahead, round {round}");
            assert!((0..40).all(|i| values[i] == (100 * round + i / 2 + i % 2) as u64), "{values:?}");
        }

        // Waited for, behind all of those.
        let mut to = vec![0; BYTES];
        host.execute(&[&carry(host, &chain[40], &mut [], &mut to, 33, third)]);
        assert!(to == chain[0] && *third == 33);
        assert!(!flying(), "nothing is left in the air");
    }
}

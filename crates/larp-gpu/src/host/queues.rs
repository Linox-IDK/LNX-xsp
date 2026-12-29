//! Lists to the card's queues, in groups, behind what they wait for.

use super::*;

impl Host {
    /// Host queue `queue` runs nothing sent to it from here on before the
    /// other queue has run what is signalled on its fence up to `value` (a
    /// value signalled already): a wait on the queue, unless it was told
    /// to wait for that much before. Counted for `why` (a `WHY_` place of
    /// `crate::queues`) if a wait was put on the queue. Taken under the
    /// lock of [`Host::waited`], so that whatever any thread sends to the
    /// queue after it returns is behind the wait.
    pub(super) fn order(&self, queue: usize, value: u64, why: usize) -> bool {
        let mut waited = self.waited.lock().unwrap_or_else(|e| e.into_inner());
        // `LARP_COMPUTE_LIST_GATE` (`crate::computegate`): waits counted by
        // queue and reason, skips, and the time stood at them.
        let gate = crate::computegate::watching();
        if gate {
            // SAFETY: plain queries.
            crate::computegate::poll(|q| unsafe { self.fences[q].GetCompletedValue() });
        }
        if value <= waited[queue] {
            if gate && value > 0 {
                crate::computegate::wait_skipped(queue, false);
            }
            return false;
        }
        // SAFETY: a plain query.
        if unsafe { self.fences[crate::queues::other(queue)].GetCompletedValue() } >= value {
            if gate {
                crate::computegate::wait_skipped(queue, true);
            }
            return false;
        }
        // SAFETY: our queue and the other queue's fence, at a value whose
        // signal is on that queue.
        if let Err(e) = unsafe { self.with_queue(queue, |q| q.Wait(&self.fences[crate::queues::other(queue)], value)) } {
            fail(format_args!("a host queue could not be told to wait for the other ({e})"));
        }
        waited[queue] = value;
        crate::queues::waited(queue, why);
        crate::computegate::wait_placed(queue, why, self.signalled[queue].load(Ordering::Acquire), value);
        crate::cardzones::behind(queue, crate::cardzones::WAIT_OTHER);
        // For the card's clock: the queue stands at this wait once what
        // was sent to it so far has run, until the other reaches `value`.
        if let Some(clock) = self.card_clock() {
            let mut state = clock.state.lock().unwrap_or_else(|e| e.into_inner());
            let before = state.sent[queue];
            state.waits[queue].push_back((before, value));
            drop(state);
            clock.waits[queue].notify_one();
        }
        true
    }

    /// Signals host queue `queue`'s fence behind what was sent to it: the
    /// value (`submitted` is the submission lock's).
    pub(super) fn signal(&self, submitted: &mut [u64; 2], queue: usize) -> windows::core::Result<u64> {
        submitted[queue] += 1;
        let value = submitted[queue];
        // SAFETY: our queue and its fence.
        unsafe { self.with_queue(queue, |q| q.Signal(&self.fences[queue], value)) }?;
        self.signalled[queue].store(value, Ordering::Release);
        Ok(value)
    }

    /// Sends a submission's `lists` to host queue `queue` and signals its
    /// fence behind them: the value. Counted as sent beside the other
    /// queue's work where that queue has work the card may still run that
    /// this one was not told to wait for (diagnostics).
    pub(super) fn send_lists(
        &self,
        submitted: &mut [u64; 2],
        queue: usize,
        lists: &[Option<ID3D12CommandList>],
    ) -> windows::core::Result<u64> {
        // (None where every list of the submission was left out: then only
        // the signal is sent.)
        if !lists.is_empty() {
            presentq::title_send(self, queue);
            crate::cardzones::sending(self, queue);
            self.execute_split(submitted, queue, lists)?;
        }
        if crate::computegate::watching() {
            // SAFETY: plain queries.
            crate::computegate::poll(|q| unsafe { self.fences[q].GetCompletedValue() });
        }
        #[cfg(feature = "diagnostics")]
        {
            let other = crate::queues::other(queue);
            let waited = self.waited.lock().unwrap_or_else(|e| e.into_inner())[queue];
            // SAFETY: a plain query.
            let done = unsafe { self.fences[other].GetCompletedValue() };
            crate::queues::sent(queue, self.signalled[other].load(Ordering::Acquire) > waited.max(done));
        }
        #[cfg(not(feature = "diagnostics"))]
        crate::queues::sent(queue, false);
        self.signal(submitted, queue)
    }

    /// `ExecuteCommandLists` of a submission's `lists` on host queue
    /// `queue`. With `LARP_COMPUTE_QUEUE=compute` the compute queue takes
    /// compute lists only: a submission's lists sent to it go in runs of
    /// one type, its compute lists to the compute queue and the layer's
    /// direct lists among them (a sync list, the copies back behind, the
    /// compare of copies in the card's memory) to the graphics queue, in
    /// their order: a run on the graphics queue behind everything sent to
    /// the compute queue before it, and the compute queue behind the run
    /// before what follows it (and before the signal the caller places
    /// behind the lists), by fence waits. A list whose type its queue does
    /// not take is not sent (counted; must be zero).
    pub(super) fn execute_split(
        &self,
        submitted: &mut [u64; 2],
        queue: usize,
        lists: &[Option<ID3D12CommandList>],
    ) -> windows::core::Result<()> {
        use crate::queues::{COMPUTE, GRAPHICS};
        crate::queues::lists_sent(queue, lists.len());
        if queue != COMPUTE || !crate::queues::compute_queue() {
            // SAFETY: closed lists and our queue.
            unsafe { self.with_queue(queue, |q| q.ExecuteCommandLists(lists)) };
            return Ok(());
        }
        // SAFETY: plain queries of closed lists.
        let compute = |l: &Option<ID3D12CommandList>| {
            l.as_ref().is_some_and(|l| unsafe { l.GetType() } == D3D12_COMMAND_LIST_TYPE_COMPUTE)
        };
        // Host queue `to` waits for what was sent to `from` so far (a value
        // signalled behind it now, or the last one if nothing was sent to
        // `from` since).
        let behind = |submitted: &mut [u64; 2], to: usize, from: usize, fresh: bool| -> windows::core::Result<()> {
            let value = if fresh { self.signal(submitted, from)? } else { self.signalled[from].load(Ordering::Acquire) };
            // `LARP_COMPUTE_WAITS=1`: as [`Host::order`] does, no wait where
            // `to` was told to wait for that much of `from`'s fence before,
            // or `from` has run that far (counted); a wait placed is noted
            // for `order`'s skip.
            let trim = crate::computegate::waits_on();
            if trim {
                let told = self.waited.lock().unwrap_or_else(|e| e.into_inner())[to];
                // SAFETY: a plain query.
                if value <= told || unsafe { self.fences[from].GetCompletedValue() } >= value {
                    crate::computegate::split_skipped();
                    return Ok(());
                }
            }
            // SAFETY: our queue and the other queue's fence, at a value
            // signalled.
            match unsafe { self.with_queue(to, |q| q.Wait(&self.fences[from], value)) } {
                Ok(()) => {
                    if trim {
                        let mut waited = self.waited.lock().unwrap_or_else(|e| e.into_inner());
                        waited[to] = waited[to].max(value);
                    }
                    crate::queues::split_wait(to);
                    crate::computegate::wait_placed(
                        to,
                        crate::computegate::WHY_SPLIT,
                        self.signalled[to].load(Ordering::Acquire),
                        value,
                    );
                }
                Err(e) => {
                    crate::queues::guard(crate::queues::EARLY_USE);
                    tracing::warn!(error = %e, "host queues: a fence wait between the queues was not placed");
                }
            }
            Ok(())
        };
        let mut start = 0;
        // The queue the last run went to, and whether it was sent since
        // its last signal.
        let mut last: Option<usize> = None;
        while start < lists.len() {
            let on_compute = compute(&lists[start]);
            let end = start + lists[start..].iter().take_while(|l| compute(l) == on_compute).count();
            let to = if on_compute { COMPUTE } else { GRAPHICS };
            match last {
                Some(from) if from != to => behind(submitted, to, from, true)?,
                // The first run on the graphics queue: behind the compute
                // queue's work before this submission.
                None if to == GRAPHICS => behind(submitted, GRAPHICS, COMPUTE, false)?,
                _ => {}
            }
            if to == GRAPHICS {
                crate::queues::split_run();
            }
            let run: Vec<Option<ID3D12CommandList>> = lists[start..end]
                .iter()
                .filter(|l| {
                    let fits = l.is_none() || compute(l) == (to == COMPUTE);
                    if !fits {
                        crate::queues::guard(crate::queues::WRONG_TYPE);
                    }
                    fits && l.is_some()
                })
                .cloned()
                .collect();
            if !run.is_empty() {
                // SAFETY: closed lists of the queue's type and our queue.
                unsafe { self.with_queue(to, |q| q.ExecuteCommandLists(&run)) };
            }
            last = Some(to);
            start = end;
        }
        // The caller signals the compute queue behind the lists: behind
        // the last run on the graphics queue too.
        if last == Some(GRAPHICS) {
            behind(submitted, COMPUTE, GRAPHICS, true)?;
        }
        Ok(())
    }

    /// [`Host::send_lists`] in groups: `lists` up to each of `ends` (places
    /// in `lists`, rising, each below its length) go to the queue with the
    /// fence signalled behind them, then the rest as `send_lists` sends
    /// them. The fence values behind the groups that `ends` closes, in
    /// order, and the value behind the last. A group's signal is reached
    /// once the card has run everything sent to the queue up to it: the
    /// mark from which a bottom-of-pipe write at the end of its last list
    /// counts ([`late_met`]).
    pub(super) fn send_groups(
        &self,
        submitted: &mut [u64; 2],
        queue: usize,
        lists: &[Option<ID3D12CommandList>],
        ends: &[usize],
    ) -> windows::core::Result<(Vec<u64>, u64)> {
        let mut marks = Vec::with_capacity(ends.len());
        let mut start = 0;
        for &end in ends {
            presentq::title_send(self, queue);
            crate::cardzones::sending(self, queue);
            self.execute_split(submitted, queue, &lists[start..end])?;
            marks.push(self.signal(submitted, queue)?);
            crate::queues::marked(queue);
            start = end;
        }
        let last = self.send_lists(submitted, queue, &lists[start..])?;
        Ok((marks, last))
    }

    /// [`Host::send_groups`] with `LARP_RT_BUILD_QUEUE=compute`'s places (`rt`: places in
    /// `lists`, rising, below its length, with what stands there, `crate::rt::buildq`): at
    /// each, the lists before it are sent and the fence is signalled behind them; the
    /// structure builds launched there go to the layer's compute queue behind that signal, and
    /// a wait for the compute queue's newest launch stands before the lists after it. The
    /// marks are those of `ends`' groups, as `send_groups` gives them.
    pub(super) fn send_groups_rt(
        &self,
        submitted: &mut [u64; 2],
        queue: usize,
        lists: &[Option<ID3D12CommandList>],
        ends: &[usize],
        rt: &[(usize, crate::rt::buildq::Boundary)],
    ) -> windows::core::Result<(Vec<u64>, u64)> {
        let mut marks = Vec::with_capacity(ends.len());
        let (mut start, mut e, mut r) = (0, 0, 0);
        loop {
            let at = match (ends.get(e), rt.get(r)) {
                (None, None) => break,
                (a, b) => (*a.unwrap_or(&usize::MAX)).min(b.map_or(usize::MAX, |b| b.0)),
            };
            if at > start {
                presentq::title_send(self, queue);
                crate::cardzones::sending(self, queue);
                self.execute_split(submitted, queue, &lists[start..at])?;
                start = at;
            }
            let launches = rt[r..].iter().take_while(|b| b.0 == at).any(|b| !b.1.launches.is_empty());
            let is_end = ends.get(e) == Some(&at);
            let mark = if is_end || launches { Some(self.signal(submitted, queue)?) } else { None };
            while ends.get(e) == Some(&at) {
                marks.push(mark.unwrap_or_default());
                crate::queues::marked(queue);
                e += 1;
            }
            while let Some((_, b)) = rt.get(r).filter(|b| b.0 == at) {
                crate::rt::buildq::boundary(&self.queues[queue], &self.fences[queue], mark, b);
                r += 1;
            }
        }
        let last = self.send_lists(submitted, queue, &lists[start..])?;
        Ok((marks, last))
    }

    /// The flights of host queue `of` the card may still be running whose
    /// fence value is above `floor`, oldest first, each with what it
    /// touches (`None`: not known), given to `f` under the line's lock,
    /// with the value of `of`'s fence the other queue was told to wait for
    /// so far ([`Host::order`]). `None` if there are none.
    pub(super) fn flights<R>(&self, of: usize, floor: u64, f: impl FnOnce(&[(u64, Option<&Touch>)], u64) -> R) -> Option<R> {
        let latest = self.signalled[of].load(Ordering::Acquire);
        let waited = self.waited.lock().unwrap_or_else(|e| e.into_inner())[crate::queues::other(of)];
        // SAFETY: a plain query.
        let done = unsafe { self.fences[of].GetCompletedValue() };
        let floor = floor.max(done);
        if latest <= floor {
            return None;
        }
        let line = line();
        let flights: Vec<(u64, Option<&Touch>)> = line
            .line
            .iter()
            .filter_map(|item| match item {
                Late::Run(flight) if flight.queue == of && flight.fence > floor => Some((flight.fence, flight.touch.as_deref())),
                _ => None,
            })
            .collect();
        if flights.is_empty() {
            return None;
        }
        Some(f(&flights, waited))
    }

    /// The title's waits put a submission to host queue `queue` behind the
    /// flights `after` names (per host queue, [`Host::execute_late`]): the
    /// other queue's fence value its work is behind by the title's waits,
    /// this one's or an earlier one's on the same queue. What is above it
    /// on the other queue the title left unordered against this submission.
    pub(super) fn title_ordered(&self, queue: usize, after: [u64; 2]) -> u64 {
        let other = after[crate::queues::other(queue)];
        self.ordered[queue].fetch_max(other, Ordering::AcqRel).max(other)
    }

    /// Before a graphics queue submission's lists (what they touch `g`) go
    /// to the card: behind each compute flight in the air they share
    /// something with ([`meet`]), behind every compute flight if the
    /// layer takes a texture a flight may read through a view picked from
    /// a heap to a copy layout ([`untold`]), and behind a compute flight
    /// whose copy back takes a texture to a copy layout that the lists may
    /// reach so ([`bracketed`]). `floor` is the compute queue's fence value
    /// the title's waits put them behind ([`Host::title_ordered`]).
    pub(super) fn graphics_lists(&self, g: &Touch, floor: u64) {
        use crate::queues::{COMPUTE, GRAPHICS};
        let Some((shared, untold)) =
            self.flights(COMPUTE, floor, |flights, waited| across(GRAPHICS, g, flights, waited, floor))
        else {
            return;
        };
        // `LARP_COMPUTE_WAITS=1`: where the could-not-tell wait below is for
        // as much of the compute queue's fence or more, it covers the shared
        // one (one fence, rising values): one wait, not two (counted).
        let folded = shared > 0
            && crate::computegate::waits_on()
            && untold.is_some_and(|(latest, _)| latest >= shared);
        if folded {
            crate::computegate::folded();
        } else {
            self.order(GRAPHICS, shared, crate::queues::WHY_SHARED);
        }
        if let Some((latest, found)) = untold {
            let waited = self.order(GRAPHICS, latest, crate::queues::WHY_UNTOLD);
            crate::queues::untold_textures(GRAPHICS, found, waited);
            if waited {
                crate::computegate::untold_found(GRAPHICS, found);
            }
        }
    }

    /// Before a compute queue submission's lists (what they touch `c`) go
    /// to the card: behind what they need of the graphics queue, and no
    /// more. One wait, for the furthest of
    /// - `title`, the graphics queue's fence value behind the list that
    ///   ends at the bottom-of-pipe write that met the title's value waits
    ///   before them (the flight's own if the write did not end its list);
    /// - with `setup` (a title list with a wait for earlier work), all sent
    ///   to the graphics queue so far;
    /// - the layer's last sends ([`Host::sends_signal`]): its own, or an
    ///   earlier submission's;
    /// - each graphics flight in the air they share something with
    ///   ([`meet`]), every one if the layer takes a texture a flight may
    ///   read through a view picked from a heap to a copy layout
    ///   ([`untold`]), and one whose copy back takes a texture to a copy
    ///   layout that the lists may reach so ([`bracketed`]);
    ///
    /// counted for the reason that asked the furthest (the title's first on
    /// a tie, then a setup list's, the sends', what both touch). `floor` is
    /// the graphics queue's fence value the title's waits put them behind
    /// ([`Host::title_ordered`]).
    pub(super) fn compute_lists(&self, c: &Touch, title: u64, floor: u64, setup: bool) {
        use crate::queues::{COMPUTE, GRAPHICS};
        let mut need = (title, crate::queues::WHY_TITLE);
        let mut raise = |value: u64, why: usize| {
            if value > need.0 {
                need = (value, why);
            }
        };
        if setup {
            raise(self.signalled[GRAPHICS].load(Ordering::Acquire), crate::queues::WHY_SETUP);
        }
        raise(self.sends_at.load(Ordering::Acquire), crate::queues::WHY_SEND);
        let mut found = [0; 2];
        if let Some((shared, untold)) = self.flights(GRAPHICS, floor, |flights, waited| across(COMPUTE, c, flights, waited, floor)) {
            raise(shared, crate::queues::WHY_SHARED);
            if let Some((latest, textures)) = untold {
                raise(latest, crate::queues::WHY_UNTOLD);
                found = textures;
            }
        }
        let (value, why) = need;
        let waited = self.order(COMPUTE, value, why) && why == crate::queues::WHY_UNTOLD;
        if found != [0; 2] {
            crate::queues::untold_textures(COMPUTE, found, waited);
            if waited {
                crate::computegate::untold_found(COMPUTE, found);
            }
        }
    }

    /// A compute queue submission's lists go behind the relay's last fetch
    /// of card copies' pieces on the graphics queue ([`RELAY_FETCH`]), if
    /// the card has not run it: a wait on the relay's own fence. Called
    /// with [`QUEUE_ORDER`] held up to the lists' `ExecuteCommandLists`, so
    /// that a fetch is either behind them (it waits for every compute flight
    /// sent before it) or ahead of them. (Not in the card's clock's waits:
    /// the compute queue counts as running while it stands there.)
    pub(super) fn behind_fetch(&self) {
        let mark = {
            let mut mark = RELAY_FETCH.lock().unwrap_or_else(|e| e.into_inner());
            match mark.as_mut() {
                Some(m) if m.told < m.value => {
                    m.told = m.value;
                    Some((m.fence.clone(), m.value))
                }
                _ => None,
            }
        };
        let Some((fence, value)) = mark else { return };
        // SAFETY: a plain query.
        if unsafe { fence.GetCompletedValue() } >= value {
            return;
        }
        // SAFETY: our queue and the relay's fence, at a value whose signal
        // is on the graphics queue.
        if let Err(e) = unsafe { self.with_queue(crate::queues::COMPUTE, |q| q.Wait(&fence, value)) } {
            fail(format_args!("the compute queue could not be told to wait for the relay's fetch ({e})"));
        }
        crate::queues::waited(crate::queues::COMPUTE, crate::queues::WHY_FETCH);
        // (On the relay's own fence: counted, not timed.)
        crate::computegate::wait_placed(crate::queues::COMPUTE, crate::queues::WHY_FETCH, 0, value);
        crate::cardzones::behind(crate::queues::COMPUTE, crate::cardzones::WAIT_FETCH);
    }
}

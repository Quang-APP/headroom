//! A few threads that share the work of one block. Nothing here waits on a lock while sound is made.
use std::{cell::UnsafeCell, sync::{Arc, atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*}}, thread::{self, Thread}, time::{Duration, Instant}};

type Job = *const (dyn Fn(usize) + Sync);
struct Desk { job: UnsafeCell<Option<Job>>, /// Round (32 bits), number of pieces (16), next piece (16): one word, so they always belong together.
    next: AtomicU64, done: AtomicUsize, stop: AtomicBool }
unsafe impl Send for Desk {}
unsafe impl Sync for Desk {}
pub struct Pool { desk: Arc<Desk>, hands: Vec<(Thread, Arc<AtomicBool>, Option<thread::JoinHandle<()>>)>, round: u32 }
impl Pool {
    /// `ready` runs once on every new thread, to raise its priority.
    pub fn new(n: usize, ready: impl Fn() + Send + Clone + 'static) -> Pool {
        let desk = Arc::new(Desk { job: UnsafeCell::new(None), next: AtomicU64::new(0), done: AtomicUsize::new(0), stop: AtomicBool::new(false) });
        let hands = (0..n).map(|i| { let (d, r) = (desk.clone(), ready.clone()); let asleep = Arc::new(AtomicBool::new(false)); let a = asleep.clone(); let h = thread::Builder::new().name(format!("sound {}", i + 1)).spawn(move || { dsp::util::quiet_floats(); r(); work(&d, &a) }).unwrap(); (h.thread().clone(), asleep, Some(h)) }).collect();
        Pool { desk, hands, round: 0 }
    }
    pub fn size(&self) -> usize { self.hands.len() }
    /// Runs `f(0)` to `f(n - 1)`, spread over the threads and this one. Comes back when all are done.
    pub fn run(&mut self, n: usize, wide: bool, f: &(dyn Fn(usize) + Sync)) {
        if !wide || n < 2 || self.hands.is_empty() { for i in 0..n { f(i); } return; }
        self.round = self.round.wrapping_add(1);
        // Safety: the pointer is used only by a thread that holds a piece of this round, and this function
        // does not return before every piece is done.
        let job: Job = unsafe { std::mem::transmute::<*const (dyn Fn(usize) + Sync + '_), Job>(f as *const _) };
        self.desk.done.store(0, Relaxed); unsafe { *self.desk.job.get() = Some(job); }
        let n = n.min(65535); self.desk.next.store((self.round as u64) << 32 | (n as u64) << 16, SeqCst);
        for (t, asleep, _) in self.hands.iter().take(n - 1) { if asleep.load(SeqCst) { t.unpark(); } }
        take(&self.desk, self.round, f);
        while self.desk.done.load(Acquire) < n { std::hint::spin_loop(); }
    }
}
fn split(c: u64) -> (u32, usize, usize) { ((c >> 32) as u32, (c >> 16) as usize & 0xFFFF, c as usize & 0xFFFF) }
/// Works on pieces of this round until none is left.
fn take(d: &Desk, round: u32, f: &(dyn Fn(usize) + Sync)) {
    let mut cur = d.next.load(Acquire);
    loop { let (r, n, i) = split(cur); if r != round || i >= n { return; } match d.next.compare_exchange_weak(cur, cur + 1, AcqRel, Acquire) { Ok(_) => { f(i); d.done.fetch_add(1, AcqRel); cur = d.next.load(Acquire); } Err(c) => cur = c } }
}
fn work(d: &Desk, asleep: &AtomicBool) {
    let mut seen = 0u32;
    loop {
        // Look out for a moment before going to sleep: the next piece of the same block comes soon.
        let t = Instant::now(); let mut k = 0u32;
        let cur = loop { let c = d.next.load(Acquire); if (c >> 32) as u32 != seen { break c; } if d.stop.load(Relaxed) { return; } std::hint::spin_loop(); k += 1; if k & 63 == 0 && t.elapsed() > Duration::from_micros(40) { asleep.store(true, SeqCst); let c = d.next.load(SeqCst); if (c >> 32) as u32 == seen && !d.stop.load(SeqCst) { thread::park(); } asleep.store(false, SeqCst); } };
        seen = (cur >> 32) as u32;
        let mut cur = cur;
        loop {
            let (r, n, i) = split(cur); if r != seen || i >= n { break; }
            // Safety: once a piece is claimed the round cannot end, so the job is this round's and still there.
            match d.next.compare_exchange_weak(cur, cur + 1, AcqRel, Acquire) { Ok(_) => { if let Some(job) = unsafe { *d.job.get() } { unsafe { (*job)(i) }; } d.done.fetch_add(1, AcqRel); cur = d.next.load(Acquire); } Err(c) => cur = c }
        }
    }
}
impl Drop for Pool { fn drop(&mut self) { self.desk.stop.store(true, SeqCst); for h in &mut self.hands { h.0.unpark(); if let Some(j) = h.2.take() { while !j.is_finished() { h.0.unpark(); thread::sleep(Duration::from_micros(200)); } let _ = j.join(); } } } }
#[cfg(test)]
mod test {
    use super::*;
    #[test] fn every_piece_once() {
        let mut p = Pool::new(3, || {}); let hits: Vec<AtomicUsize> = (0..37).map(|_| AtomicUsize::new(0)).collect();
        for r in 0..20000 { let n = 1 + r % 37; p.run(n, true, &|i| { hits[i].fetch_add(1, Relaxed); }); if r % 1000 == 0 { thread::sleep(Duration::from_micros(300)); } }
        for (i, h) in hits.iter().enumerate() { let want = (0..20000).filter(|r| r % 37 >= i).count(); assert_eq!(h.load(Relaxed), want, "{i}"); }
    }
}

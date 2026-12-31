//! The steady ticks of a recorded note block song, which may run a little slow, drift, or change to other ones on the way.

use std::f64::consts::TAU;

/// How far apart the places are at which the ticks are looked at anew, in seconds.
const SPAN: f64 = 10.;
const SLOWEST: f64 = 3.9;
const FASTEST: f64 = 20.6;

/// Steady ticks. All times are from where they begin.
#[derive(Clone, Debug)]
struct Pace {
    /// Ticks a second.
    rate: f64,
    /// How many ticks after a whole number of them the song's lie, for each [`SPAN`].
    shift: Vec<f64>,
    /// How far from its tick something may begin, in seconds.
    near: f64,
    /// How many of the strikes that chance wouldn't put on a tick are on one, 0 to 1.
    sure: f64,
}

/// A frame of a 60 Hz video, and a little more where the ticks are far apart.
fn frame(rate: f64) -> f64 {
    (0.3 / rate).clamp(0.0125, 0.0215)
}

impl Pace {
    /// The tick at a time and how many seconds that is off it.
    fn tick(&self, at: f64) -> (i64, f64) {
        let place = (at / SPAN - 0.5).clamp(0., (self.shift.len() - 1) as f64);
        let i = place as usize;
        let shift = self.shift[i] + (self.shift[(i + 1).min(self.shift.len() - 1)] - self.shift[i]) * place.fract();
        let ticks = at * self.rate - shift;
        (ticks.round() as i64, (ticks - ticks.round()) / self.rate)
    }

    /// The tick at a time, if there is one.
    fn place(&self, at: f64) -> Option<i64> {
        let (tick, off) = self.tick(at);
        (off.abs() < self.near).then_some(tick)
    }

    /// The rate as a song would have it: Note Block Studio goes in quarters, of which every second tick may be all that is used.
    fn written(&self) -> f64 {
        [4., 8.].iter().map(|part| (self.rate * part).round() / part).find(|r| (r / self.rate - 1.).abs() < 0.003).unwrap_or(self.rate)
    }

    /// Puts the ticks where strikes `(second, strength)` begin.
    fn follow(&mut self, starts: &[(f64, f64)]) {
        let mut last: Option<f64> = None;
        let found: Vec<Option<f64>> = (0..self.shift.len())
            .map(|i| {
                let near = starts.iter().filter(|s| (s.0 / SPAN - 0.5 - i as f64).abs() < 1.);
                let (x, y, all) = near.fold((0., 0., 0.), |(x, y, all), (at, much)| {
                    let (sin, cos) = (TAU * self.rate * at).sin_cos();
                    (x + much * cos, y + much * sin, all + much)
                });
                if x.hypot(y) <= 0.2 * all {
                    return None;
                }
                let shift = y.atan2(x) / TAU;
                // the same place on the circle, nearest to the last one
                last = Some(shift + last.map_or(0., |l| (l - shift).round()));
                last
            })
            .collect();
        let mut now = found.iter().flatten().next().copied().unwrap_or(0.);
        self.shift.clear();
        for shift in found {
            now = shift.unwrap_or(now);
            self.shift.push(now);
        }
        // songs recorded in the game are up to half a game tick off: as far out as strikes gather, they belong to the tick
        const RING: f64 = 0.004;
        let mut rings = vec![0f64; (0.5 / self.rate / RING) as usize + 1];
        starts.iter().for_each(|s| rings[(self.tick(s.0).1.abs() / RING) as usize] += s.1);
        rings.pop();
        let far = &rings[rings.len() * 2 / 3..];
        let strays = far.iter().sum::<f64>() / far.len().max(1) as f64;
        let first = (frame(self.rate) / RING).ceil() as usize;
        let gathered = rings.iter().skip(first).take_while(|r| **r > 2. * strays + 0.01 * starts.iter().map(|s| s.1).sum::<f64>()).count();
        self.near = if gathered == 0 { frame(self.rate) } else { ((first + gathered) as f64 * RING).min(0.4 / self.rate) };
    }

    fn at_rate(rate: f64, starts: &[(f64, f64)], seconds: f64) -> Self {
        let mut pace = Self { rate, shift: vec![0.; (seconds / SPAN).ceil().max(1.) as usize], near: frame(rate), sure: 0. };
        pace.follow(starts);
        for _ in 0..4 {
            // if the shift grows all the time, the rate is wrong
            let n = pace.shift.len() as f64;
            let middle = (n - 1.) / 2.;
            let (sum, squares) = pace.shift.iter().enumerate().fold((0., 0.), |(sum, squares), (i, s)| (sum + (i as f64 - middle) * s, squares + (i as f64 - middle).powi(2)));
            if n > 2. {
                pace.rate -= sum / squares / SPAN;
                pace.follow(starts);
            }
        }
        pace
    }

    /// The share of the strikes that are on a tick.
    fn hold(&self, starts: &[(f64, f64)]) -> f64 {
        let (on, all) = starts.iter().fold((0., 0.), |(on, all), s| (on + if self.place(s.0).is_some() { s.1 } else { 0. }, all + s.1));
        on / f64::max(all, 1e-12)
    }

    fn surely(&self, starts: &[(f64, f64)]) -> f64 {
        let chance = 2. * self.near * self.rate;
        (self.hold(starts) - chance) / (1. - chance)
    }

    /// Whether this pace has strikes on the ticks that a slower one lacks, more than strays would give.
    fn needed(&self, slower: &Self, starts: &[(f64, f64)]) -> bool {
        let near = self.near;
        let hold = |p: &Self| {
            let (on, all) = starts.iter().fold((0., 0.), |(on, all), s| (on + if p.tick(s.0).1.abs() < near { s.1 } else { 0. }, all + s.1));
            on / f64::max(all, 1e-12)
        };
        let part = |rate: f64| (2. * near * rate).min(0.95);
        let (mine, its) = (hold(self), hold(slower));
        let strays = (1. - mine) / (1. - part(self.rate));
        let chance = strays * (part(self.rate) - part(slower.rate));
        // if all that the slower one misses were strays, so many of them could be on the other ticks by luck
        let all_strays = (1. - its) / (1. - part(slower.rate)) * (part(self.rate) - part(slower.rate));
        let luck = all_strays + 2. * (all_strays / starts.len() as f64).sqrt();
        // ticks so close that nearly everything is near one prove nothing
        2. * near * self.rate < 0.75 && mine - its > luck && mine - its > 1.5 * chance && mine - its - chance > 0.022
    }

    /// Finds the pace of a song from where its strikes begin, `(second, strength)`. None if they follow none.
    fn find(starts: &[(f64, f64)], seconds: f64) -> Option<Self> {
        const WINDOW: f64 = 15.;
        const STEP: f64 = 0.004;
        const BEGIN: f64 = 4.;
        if starts.len() < 8 {
            return None;
        }
        // how well the strikes of every quarter of a minute agree on a rate, for all rates
        let mut agree = vec![0f64; (26. / STEP) as usize];
        for w in 0..(seconds / WINDOW).ceil() as usize {
            // from a rate to the next, each strike's angle turns by the same amount
            let mut angles: Vec<[f64; 4]> = starts
                .iter()
                .filter(|s| (s.0 / WINDOW) as usize == w)
                .map(|(at, much)| {
                    let at = at - w as f64 * WINDOW;
                    let ((sin, cos), (turn_sin, turn_cos)) = ((TAU * BEGIN * at).sin_cos(), (TAU * STEP * at).sin_cos());
                    [cos * much, sin * much, turn_cos, turn_sin]
                })
                .collect();
            for agree in &mut agree {
                let (mut x, mut y) = (0., 0.);
                for [cos, sin, turn_cos, turn_sin] in &mut angles {
                    x += *cos;
                    y += *sin;
                    (*cos, *sin) = (*cos * *turn_cos - *sin * *turn_sin, *cos * *turn_sin + *sin * *turn_cos);
                }
                *agree += x.hypot(y);
            }
        }
        let all: f64 = starts.iter().map(|s| s.1).sum();
        let best = (0..agree.len()).max_by(|&a, &b| agree[a].total_cmp(&agree[b]))?;
        if agree[best] < 0.25 * all {
            return None;
        }
        let at = |rate: f64| (SLOWEST..FASTEST).contains(&rate).then(|| Self::at_rate(rate, starts, seconds));
        let rate = BEGIN + best as f64 * STEP;
        let mut now = Self::at_rate(rate, starts, seconds);
        // slower as long as only strays are lost by it, or else faster if there are strikes between the ticks
        let mut slowed = false;
        // no song is as fast as that: every second, third or so of these ticks is one
        if now.rate > FASTEST
            && let Some(slower) = [2., 3., 4., 5., 6.].iter().filter_map(|by| at(now.rate / by)).max_by(|a, b| a.surely(starts).total_cmp(&b.surely(starts)))
        {
            now = slower;
            slowed = true;
        }
        while let Some(slower) = [3., 2.].iter().filter_map(|by| at(now.rate / by)).find(|s| !now.needed(s, starts)) {
            now = slower;
            slowed = true;
        }
        if !slowed && let Some(faster) = [2., 3.].iter().filter_map(|by| at(now.rate * by)).find(|f| f.needed(&now, starts)) {
            now = faster;
        }
        now.sure = now.surely(starts);
        (now.rate < FASTEST && now.hold(starts) > 0.4).then_some(now)
    }
}

/// All the paces of a song, each with the second from which on it is the one.
#[derive(Clone, Debug)]
pub struct Paces(Vec<(f64, Pace)>);

/// The strikes from one time to another, with their times from there.
fn between(starts: &[(f64, f64)], from: f64, to: f64) -> Vec<(f64, f64)> {
    starts.iter().filter(|s| (from..to).contains(&s.0)).map(|s| (s.0 - from, s.1)).collect()
}

impl Paces {
    /// Finds the pace, and others where that one doesn't fit for long.
    pub fn find(starts: &[(f64, f64)], seconds: f64) -> Option<Self> {
        let whole = Pace::find(starts, seconds)?;
        let mut all = Vec::new();
        Self::divide(starts, 0., seconds, whole, &mut all);
        // the change is where most strikes are on the ticks of the pace before and the one after it
        for i in 1..all.len() {
            let ((before_from, before), (from, after)) = (all[i - 1].clone(), all[i].clone());
            let near: Vec<(f64, f64)> = starts.iter().filter(|s| (s.0 - from).abs() < 1.5 * SPAN).copied().collect();
            let on = |pace: &Pace, from: f64, s: &(f64, f64)| if pace.place(s.0 - from).is_some() { s.1 } else { 0. };
            let fits = |at: f64| near.iter().map(|s| if s.0 < at { on(&before, before_from, s) } else { on(&after, from, s) }).sum::<f64>();
            if let Some(best) = near.iter().map(|s| s.0 - 0.01).max_by(|a, b| fits(*a).total_cmp(&fits(*b))) {
                // the later pace keeps its ticks, counted from another moment
                let mut after = after;
                after.shift.iter_mut().for_each(|s| *s -= (best - from) * after.rate);
                all[i] = (best, after);
            }
        }
        let mut paces = Self(all);
        paces.follow(starts);
        Some(paces)
    }

    fn divide(starts: &[(f64, f64)], from: f64, to: f64, pace: Pace, out: &mut Vec<(f64, Pace)>) {
        const LEAST: usize = 3;
        let mine = between(starts, from, to);
        let spans = ((to - from) / SPAN).ceil() as usize;
        let off: Vec<bool> = (0..spans).map(|i| (i as f64 * SPAN, (i + 1) as f64 * SPAN)).map(|(a, b)| mine.iter().filter(|s| (a..b).contains(&s.0)).copied().collect::<Vec<_>>()).map(|s| s.len() >= 8 && pace.surely(&s) < 0.35).collect();
        let longest = (0..spans).filter(|&i| off[i] && (i == 0 || !off[i - 1])).map(|i| (i, i + off[i..].iter().take_while(|o| **o).count())).max_by_key(|r| r.1 - r.0);
        if let Some((a, b)) = longest.filter(|r| r.1 - r.0 >= LEAST) {
            let cut = |i: usize| (from + i as f64 * SPAN).min(to);
            let other = Pace::find(&between(starts, cut(a), cut(b)), cut(b) - cut(a)).filter(|p| p.sure > 0.6);
            if let Some(other) = other {
                for (a, b) in [(0, a), (a, b), (b, spans)] {
                    let piece = (cut(b) - cut(a) > 0.).then(|| between(starts, cut(a), cut(b)));
                    if let Some(piece) = piece {
                        let found = Pace::find(&piece, cut(b) - cut(a)).unwrap_or_else(|| Pace::at_rate(if a > 0 { other.rate } else { pace.rate }, &piece, cut(b) - cut(a)));
                        Self::divide(starts, cut(a), cut(b), found, out);
                    }
                }
                return;
            }
        }
        out.push((from, pace));
    }

    fn part(&self, at: f64) -> usize {
        self.0.partition_point(|p| p.0 <= at).max(1) - 1
    }

    /// The tick at a time, if there is one. Its number only tells it from others.
    pub fn place(&self, at: f64) -> Option<(usize, i64)> {
        let i = self.part(at);
        Some((i, self.0[i].1.place(at - self.0[i].0)?))
    }

    /// How many times as many ticks the song has, told by where the strikes `(second, strength)` lie that begin between these. The loud
    /// ones may leave out every second tick, or two of three. None if there is nothing on ticks between, only strays all over.
    pub fn missing(&self, starts: &[(f64, f64)]) -> Option<f64> {
        const PARTS: usize = 24;
        // all of the time between two ticks, in parts, and what begins there: how much and how often
        let mut parts = [(0f64, 0f64); PARTS];
        for &(at, much) in starts {
            let i = self.part(at);
            let pace = &self.0[i].1;
            let part = (pace.tick(at - self.0[i].0).1 * pace.rate * PARTS as f64).round().rem_euclid(PARTS as f64) as usize % PARTS;
            parts[part] = (parts[part].0 + much, parts[part].1 + 1.);
        }
        let near = |part: usize, by: usize| (0..by).any(|k| part.abs_diff(k * PARTS / by).min(PARTS - part.abs_diff(k * PARTS / by)) <= 1);
        // what is close to a tick that is known may be that one's
        let open = |part: &usize| (3..=PARTS - 3).contains(part);
        let mean = |which: &dyn Fn(usize) -> bool| {
            let all: Vec<(f64, f64)> = (0..PARTS).filter(|p| open(p) && which(*p)).map(|p| parts[p]).collect();
            let sum = all.iter().fold((0., 0.), |s, p| (s.0 + p.0, s.1 + p.1));
            (sum.0 / all.len() as f64, sum.1 / all.len() as f64, sum.1)
        };
        let stands_out = |by: usize| {
            let (on, off) = (mean(&|p| near(p, by)), mean(&|p| !near(p, by)));
            if crate::lab::num("SHOW", 0.) > 0. {
                eprintln!("{by} times the ticks: {on:?} on them, {off:?} between {:?}", parts.map(|p| format!("{:.1}/{}", p.0, p.1)).join(" "));
            }
            (on.2 >= 12. && on.1 > 1.5 * off.1).then_some(on.0 / off.0.max(1e-9)).filter(|much| *much > 1.8)
        };
        [2, 3].into_iter().filter(|by| self.faster(*by as f64).is_some()).filter_map(|by| Some((by, stands_out(by)?))).max_by(|a, b| a.1.total_cmp(&b.1)).map(|b| b.0 as f64)
    }

    /// The same with `by` ticks for each of these. None if those come faster than a song has them.
    pub fn faster(&self, by: f64) -> Option<Self> {
        let quick = |(from, p): &(f64, Pace)| {
            let rate = p.rate * by;
            (rate < 27.).then(|| (*from, Pace { rate, shift: p.shift.iter().map(|s| s * by).collect(), near: frame(rate).min(0.4 / rate), sure: p.sure }))
        };
        self.0.iter().map(quick).collect::<Option<_>>().map(Self)
    }

    /// The tick at a time, even if that is far off it, and by how many seconds it is.
    pub fn nearest(&self, at: f64) -> ((usize, i64), f64) {
        let i = self.part(at);
        let (tick, off) = self.0[i].1.tick(at - self.0[i].0);
        ((i, tick), off)
    }

    /// When all ticks up to a second are, and how far from them something may begin.
    pub fn all(&self, seconds: f64) -> Vec<(f64, f64)> {
        let mut all = Vec::new();
        for (i, (from, pace)) in self.0.iter().enumerate() {
            let to = self.0.get(i + 1).map_or(seconds, |p| p.0);
            let mut at = from - pace.tick(0.).1;
            while at < to {
                if at >= *from {
                    all.push((at, pace.near));
                }
                // to the next tick, wherever the shift has moved it
                at += 1. / pace.rate;
                at -= pace.tick(at - from).1;
            }
        }
        all
    }

    /// Puts the ticks where strikes `(second, strength)` begin.
    pub fn follow(&mut self, starts: &[(f64, f64)]) {
        for i in 0..self.0.len() {
            let to = self.0.get(i + 1).map_or(f64::INFINITY, |p| p.0);
            let (from, pace) = &mut self.0[i];
            pace.follow(&between(starts, *from, to));
        }
    }

    /// How many of the strikes that chance wouldn't put on a tick are on one, 0 to 1.
    pub fn sure(&self) -> f64 {
        self.0.iter().map(|p| p.1.sure).fold(1., f64::min)
    }

    /// Ticks from 0 on for things that begin at these seconds, and how many of them make a second. A song has but one such rate.
    pub fn written(&self, at: &[f64]) -> (Vec<i64>, f64) {
        let whole = |i: usize| (i, self.0[i].1.written());
        if self.0.len() == 1 {
            return (at.iter().map(|at| self.0[0].1.tick(*at).0).collect(), whole(0).1);
        }
        // exactly where the ticks are, in seconds
        let ideal: Vec<f64> = at
            .iter()
            .map(|&at| {
                let (from, pace) = &self.0[self.part(at)];
                at - pace.tick(at - from).1
            })
            .collect();
        // the rate that all ticks of all paces are nearest to, and as slow as possible
        let mut rates: Vec<f64> = (0..self.0.len()).map(whole).flat_map(|(_, r)| (1..=4).map(move |by| r * by as f64)).chain([20.]).filter(|r| (5. ..=20.).contains(r)).collect();
        rates.sort_by(f64::total_cmp);
        let first = ideal.first().copied().unwrap_or(0.);
        let off = |rate: f64| ideal.iter().map(|at| (at - first) * rate).map(|t| (t - t.round()).abs() / rate).sum::<f64>() / ideal.len().max(1) as f64;
        let least = rates.iter().map(|r| off(*r)).fold(f64::MAX, f64::min);
        let rate = rates.iter().copied().find(|r| off(*r) < least + 0.001).unwrap_or(20.);
        (ideal.iter().map(|at| ((at - first) * rate).round() as i64).collect(), rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers from 0 to 1.
    fn dice() -> impl FnMut() -> f64 {
        let mut z = 11u64;
        move || {
            z = z.wrapping_mul(6364136223846793005).wrapping_add(1);
            (z >> 33) as f64 / (1u64 << 31) as f64
        }
    }

    /// Strikes on ticks, each up to `shake` seconds off, with a few strays between.
    fn strikes(rate: f64, from: f64, to: f64, shake: f64) -> Vec<(f64, f64)> {
        let mut dice = dice();
        let ticks = (0..((to - from) * rate) as usize).filter(|t| t % 4 == 0 || t % 7 == 1 || t % 16 == 11);
        let mut all: Vec<(f64, f64)> = ticks.map(|t| (from + 0.21 + t as f64 / rate, 1.)).collect();
        all.iter_mut().for_each(|s| s.0 += (dice() * 2. - 1.) * shake);
        all.extend((0..all.len() / 12).map(|_| (from + dice() * (to - from), 0.6)));
        all.retain(|s| s.0 < to);
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all
    }

    #[test]
    fn steady_songs_keep_their_ticks() {
        for (rate, shake) in [(5.375, 0.025), (8., 0.009), (11.98, 0.009), (13.25, 0.009), (20., 0.006)] {
            let starts = strikes(rate, 0., 150., shake);
            let paces = Paces::find(&starts, 150.).unwrap();
            assert!(paces.sure() > 0.6, "{rate}: {paces:?}");
            let on = [100, 104, 108].map(|t| 0.21 + t as f64 / rate);
            let (ticks, written) = paces.written(&on);
            // 11.98 is a song at 12 whose recording runs slow
            assert!((written - (rate * 8.).round() / 8.).abs() < 1e-9, "{rate}: {written}");
            assert_eq!([ticks[1] - ticks[0], ticks[2] - ticks[1]], [4, 4]);
        }
    }

    #[test]
    fn soft_notes_show_the_ticks_between() {
        // all that is loud is on every second or third tick (6 of 12 or 18 a second), and what is soft on all of them
        for (by, soft) in [(None, 0), (Some(2.), 2), (Some(3.), 3)] {
            let loud = strikes(6., 0., 150., 0.004);
            let paces = Paces::find(&loud, 150.).unwrap();
            let (mut dice, mut all) = (dice(), loud);
            all.extend((0..900 * soft).filter(|t| t % soft.max(1) != 0 && t % 5 < 2).map(|t| (0.21 + t as f64 / 6. / soft as f64, 0.15)));
            // and strays all over, as the ends of loud notes leave them
            all.extend((0..300).map(|_| (dice() * 150., 0.1)));
            assert_eq!(paces.missing(&all), by, "{soft}");
        }
    }

    #[test]
    fn a_pace_too_fast_for_a_song_is_halved() {
        // everything on every second tick of 12 is just as well on every fourth of 24
        let starts: Vec<(f64, f64)> = strikes(6., 0., 40., 0.002).into_iter().collect();
        let paces = Paces::find(&starts, 40.).unwrap();
        assert!([6., 12.].iter().any(|r| (paces.0[0].1.rate - r).abs() < 0.05) && paces.sure() > 0.8, "{paces:?}");
    }

    #[test]
    fn a_song_may_change_its_pace() {
        let mut starts = strikes(10., 0., 121., 0.009);
        starts.extend(strikes(11.5, 121., 220., 0.009));
        let paces = Paces::find(&starts, 220.).unwrap();
        assert_eq!(paces.0.len(), 2, "{paces:?}");
        assert!((paces.0[0].1.rate - 10.).abs() < 0.02 && (paces.0[1].1.rate - 11.5).abs() < 0.02 && (paces.0[1].0 - 121.).abs() < 1., "{paces:?}");
        let on: f64 = starts.iter().filter(|s| paces.place(s.0).is_some()).map(|s| s.1).sum();
        assert!(on > 0.93 * starts.iter().map(|s| s.1).sum::<f64>());
        let (ticks, rate) = paces.written(&[1.21, 200.21]);
        assert!(((ticks[1] - ticks[0]) as f64 / rate - 199.).abs() < 0.06);
    }

    #[test]
    fn free_music_has_no_pace() {
        let mut dice = dice();
        let mut at = 0.;
        let starts: Vec<(f64, f64)> = (0..500)
            .map(|_| {
                at += 0.08 + dice() * 0.5;
                (at, 1.)
            })
            .collect();
        assert!(Paces::find(&starts, at).is_none_or(|p| p.sure() < 0.4));
        assert!(Paces::find(&[], 10.).is_none());
    }
}

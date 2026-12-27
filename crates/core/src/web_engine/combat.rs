//! Faithful port of the webapp event engine (`warframe-autobuild/src/engines/combat.ts`).
//!
//! Shared by deterministic expected-value `discrete_once` / `discrete_sustained`
//! (`engageDiscrete` / `engageDiscreteOnce` in `fight.ts`) and stochastic `run_fight_sim`
//! (`fightSim`). Same shots/reload schedule, dynamic Galvanized/arcane stacks, status caps and
//! expiry, DoT tick schedules/combine rules, armor strip ramp, shield/Overguard break rules.

// Port keeps the reference structure (including fields/branches that the webapp only reads in
// some modes or leaves dormant), so silence dead-code/unused-assignment noise for this module.
#![allow(dead_code, unused_mut, unused_assignments)]

use crate::web_engine::fight::{
    SHIELD_GATE_DURATION, SHIELD_GATE_LEAK, shield_gate_multiplier, shield_recharge_delay,
    shield_recharge_integral, shield_recharge_pct_per_sec,
};
use crate::web_engine::sim::{self, Config, RANDOM_STATUS, TYPES};
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

const EPS: f64 = 1e-9;
const RANDOM_STATUS_LEN: usize = 13;

/* ---------------- deterministic RNG (sim.ts `rng`) ---------------- */

/// Exact port of the webapp `S.rng(seed)` (Mulberry32-like with `Math.imul`).
#[derive(Debug, Clone)]
pub struct Rng {
    a: i32,
}

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self { a: seed as i32 }
    }

    /// One output in `[0, 1)`, matching the JS bitwise operations exactly.
    pub fn next(&mut self) -> f64 {
        let mut a = self.a;
        a = a.wrapping_add(0x6D2B79F5);
        self.a = a;
        let t0 = a ^ ((a as u32 >> 15) as i32);
        let mut t = t0.wrapping_mul(1 | a);
        let t1 = t ^ ((t as u32 >> 7) as i32);
        let t2 = t1.wrapping_mul(61 | t);
        t = t.wrapping_add(t2) ^ t;
        let t3 = t ^ ((t as u32 >> 14) as i32);
        (t3 as u32) as f64 / 4294967296.0
    }
}

enum RandSource {
    Rng(Rng),
    Fixed(f64),
}

impl RandSource {
    fn next(&mut self) -> f64 {
        match self {
            RandSource::Rng(r) => r.next(),
            RandSource::Fixed(v) => *v,
        }
    }
}

/* ---------------- heap (exact MinHeap port) ---------------- */

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EventKind {
    Dot,
    Blast,
    Heat,
    Sample,
}

#[derive(Debug, Clone)]
struct GasInst {
    active: bool,
    exp: f64,
}
type GasRef = Rc<RefCell<GasInst>>;

#[derive(Debug, Clone)]
struct DotEvent {
    t: f64,
    kind: EventKind,
    type_: Option<String>,
    raw: f64,
    active: Rc<Cell<bool>>,
    generation: i64,
    gas: Option<GasRef>,
    id: u64,
}

struct MinHeap {
    a: Vec<DotEvent>,
}

impl MinHeap {
    fn new() -> Self {
        Self { a: Vec::new() }
    }

    fn peek(&self) -> Option<&DotEvent> {
        self.a.first()
    }

    fn push(&mut self, v: DotEvent) {
        self.a.push(v);
        let mut i = self.a.len() - 1;
        while i > 0 {
            let p = (i - 1) >> 1;
            if self.a[p].t <= self.a[i].t {
                break;
            }
            self.a.swap(p, i);
            i = p;
        }
    }

    fn pop(&mut self) -> Option<DotEvent> {
        let last = self.a.pop()?;
        if self.a.is_empty() {
            return Some(last);
        }
        let top = std::mem::replace(&mut self.a[0], last);
        let mut i = 0usize;
        loop {
            let l = i * 2 + 1;
            let r = l + 1;
            let mut m = i;
            if l < self.a.len() && self.a[l].t < self.a[m].t {
                m = l;
            }
            if r < self.a.len() && self.a[r].t < self.a[m].t {
                m = r;
            }
            if m == i {
                break;
            }
            self.a.swap(m, i);
            i = m;
        }
        Some(top)
    }
}

/* ---------------- state tables ---------------- */

#[derive(Debug, Clone, Copy)]
struct StackEntry {
    amt: f64,
    exp: f64,
}
type StackTable = HashMap<String, Vec<StackEntry>>;

#[derive(Debug, Clone, Copy)]
struct BuffStack {
    n: f64,
    exp: f64,
    dur: f64,
    max: f64,
}

#[derive(Debug, Clone, Copy)]
struct ChipShot {
    t: f64,
    p_h: f64,
    p_t: f64,
}

#[derive(Debug, Clone, Copy)]
struct HeatState {
    id: i64,
    tick_dmg: f64,
    expiry: f64,
    next_tick: f64,
    ramp_start: f64,
    stacks: f64,
}

#[derive(Debug, Clone)]
struct BlastEntry {
    raw: f64,
    amt: f64,
    ev: DotEvent,
}

#[derive(Debug, Clone, Copy)]
struct Plated {
    start: f64,
    until: f64,
    bonus: f64,
}

#[derive(Debug, Clone, Copy)]
struct Enervate {
    n: f64,
    big: f64,
    last_inc: f64,
}

#[derive(Debug, Clone, Copy)]
struct KillEv {
    t: f64,
    weak: bool,
    generation: i64,
    arc_n: f64,
}

#[derive(Debug, Clone, Default)]
struct Events {
    kills: Vec<KillEv>,
    reloads: Vec<ReloadEvent>,
    shots: Vec<f64>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Packet {
    o: f64,
    s: f64,
    h_tox: f64,
    h_non: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct CritAt {
    cc: f64,
    eff: f64,
    pc: f64,
    mult: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct TargetState {
    punc: f64,
    viral: f64,
    mag: f64,
    corr: f64,
    arm_e: f64,
    u: f64,
    pun_cc: f64,
    viral_e: f64,
    mag_e: f64,
    cc_body_raw: f64,
    cc_wp_raw: f64,
    cc_body_eff: CritAt,
    cc_wp_eff: CritAt,
    cm: f64,
    cold_bonus: f64,
    crit_e: f64,
    crit_direct: f64,
    unique_statuses: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct ChipProbs {
    p_head: f64,
    p_tail: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct PlayerStats {
    multishot: f64,
    cc_body: f64,
    cc_wp: f64,
    cm: f64,
    cold_bonus: f64,
    cold_stacks: f64,
    frozen: bool,
    shiver_bonus: f64,
    mult_shiver: f64,
    additive: f64,
    sc: f64,
    p: f64,
    gs: f64,
    chip: ChipProbs,
    ammo_cost: f64,
    reload: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct DirectOpts {
    weight: Option<f64>,
    crit_mult: Option<f64>,
    is_wp: bool,
    wp: Option<f64>,
    shot_out: Option<f64>,
    fixed_crit: Option<f64>,
}

#[derive(Debug, Clone, Default)]
struct ApplyMeta {
    weak: bool,
    gate_bypass: Option<f64>,
    gated: bool,
    layer_break: bool,
    source: Option<String>,
}

impl ApplyMeta {
    fn new() -> Self {
        Self {
            layer_break: true,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ProcMeta {
    no_arcane: bool,
    proc_scale: f64,
}

impl Default for ProcMeta {
    fn default() -> Self {
        Self {
            no_arcane: false,
            proc_scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BuffExt {
    pub min: f64,
    pub max: f64,
}

const BUFF_KEYS: [&str; 14] = [
    "enS",
    "gsN",
    "gcN",
    "gdN",
    "gsDurN",
    "galvCdN",
    "arcN",
    "flareStacks",
    "frostSet",
    "voltage",
    "crux",
    "plated",
    "chipHeads",
    "chipTails",
];

#[derive(Clone, Copy)]
struct BuffSnapshot {
    vals: [f64; 14],
}

impl BuffSnapshot {
    fn get(&self, key: &str) -> f64 {
        BUFF_KEYS
            .iter()
            .position(|k| *k == key)
            .map(|i| self.vals[i])
            .unwrap_or(0.0)
    }
}

/* ---------------- tables / helpers ---------------- */

fn types_cap(ty: &str) -> f64 {
    match ty {
        "Cold" | "Viral" | "Magnetic" | "Corrosive" | "Tau" | "Radiation" | "Impact" | "Gas"
        | "Blast" => 10.0,
        "Puncture" => 5.0,
        _ => f64::INFINITY,
    }
}

fn enemy_mod(enemy: &Value, ty: &str) -> f64 {
    enemy
        .get("mods")
        .and_then(|m| m.get(ty))
        .map(sim::vnum)
        .unwrap_or(1.0)
}

fn active(status: &StackTable, ty: &str, t: f64) -> f64 {
    let Some(a) = status.get(ty) else {
        return 0.0;
    };
    let mut s = 0.0;
    for e in a {
        if e.exp > t + EPS {
            s += e.amt;
        }
    }
    s
}

fn prune(status: &mut StackTable, ty: &str, t: f64) {
    if let Some(a) = status.get_mut(ty) {
        let mut i = a.len();
        while i > 0 {
            i -= 1;
            if a[i].exp <= t + EPS {
                a.remove(i);
            }
        }
    }
}

fn add_stack(status: &mut StackTable, ty: &str, amt: f64, t: f64, dur: f64, cap: f64) -> f64 {
    if !(amt > EPS) {
        return 0.0;
    }
    prune(status, ty, t);
    let a = status.entry(ty.to_string()).or_default();
    let add = if cap < f64::INFINITY {
        amt.min(cap)
    } else {
        amt
    };
    if cap < f64::INFINITY {
        let mut total = 0.0;
        for e in a.iter() {
            total += e.amt;
        }
        let mut over = total + add - cap;
        while over > EPS && !a.is_empty() {
            if a[0].amt <= over + EPS {
                over -= a[0].amt;
                a.remove(0);
            } else {
                a[0].amt -= over;
                over = 0.0;
            }
        }
    }
    if add > EPS {
        a.push(StackEntry {
            amt: add,
            exp: t + dur,
        });
    }
    add
}

/* ---------------- trace ---------------- */

const STATE_KEYS: [&str; 6] = [
    "overguard",
    "shield",
    "health",
    "total",
    "reloading",
    "kills",
];
const ST_OVERG: usize = 0;
const ST_SHIELD: usize = 1;
const ST_HEALTH: usize = 2;
const ST_TOTAL: usize = 3;
const ST_RELOADING: usize = 4;
const ST_KILLS: usize = 5;

#[derive(Debug, Clone)]
pub struct TraceDamage {
    pub direct: f64,
    pub dot: f64,
    pub arcane: f64,
    pub magnetic: f64,
    pub blast: f64,
}

#[derive(Debug, Clone)]
pub struct TraceSummary {
    pub shots: f64,
    pub crit_rate: f64,
    pub reload_time: f64,
    pub damage: TraceDamage,
    pub procs: HashMap<String, f64>,
    pub kills: f64,
    pub ttk: Option<f64>,
    pub first_ttk: Option<f64>,
    pub killed_runs: f64,
}

#[derive(Debug, Clone)]
pub struct Trace {
    pub dt: f64,
    pub n: usize,
    pub t_max: f64,
    pub states: HashMap<String, Vec<f64>>,
    pub dmg: HashMap<String, Vec<f64>>,
    pub shots: Vec<f64>,
    pub procs: Vec<f64>,
    pub status: HashMap<String, Vec<f64>>,
    pub buff_series: HashMap<String, Vec<f64>>,
    pub reloads: Vec<ReloadEvent>,
    pub kill_events: Vec<f64>,
    pub summary: Option<TraceSummary>,
    last: [f64; 6],
    last_idx: i64,
    kills_count: f64,
    dmg_per_sec: Vec<f64>,
}

impl Trace {
    pub fn new(t_max: f64) -> Self {
        let dt = if t_max <= 30.0 {
            0.05
        } else if t_max <= 120.0 {
            0.1
        } else {
            0.25
        };
        let n = (t_max / dt).floor() as usize + 1;
        let zeros = || vec![0.0_f64; n];
        let mut states = HashMap::new();
        for k in STATE_KEYS {
            states.insert(k.to_string(), zeros());
        }
        let mut dmg = HashMap::new();
        for k in ["direct", "dot", "other"] {
            dmg.insert(k.to_string(), zeros());
        }
        let bins = t_max.ceil() as usize;
        Self {
            dt,
            n,
            t_max,
            states,
            dmg,
            shots: zeros(),
            procs: zeros(),
            status: HashMap::new(),
            buff_series: HashMap::new(),
            reloads: Vec::new(),
            kill_events: Vec::new(),
            summary: None,
            last: [0.0; 6],
            last_idx: -1,
            kills_count: 0.0,
            dmg_per_sec: vec![0.0; bins],
        }
    }

    fn idx(&self, t: f64) -> usize {
        let i = ((t + 1e-9) / self.dt).floor();
        if i < 0.0 {
            0
        } else if i as usize >= self.n {
            self.n - 1
        } else {
            i as usize
        }
    }

    fn fill_to(&mut self, i: usize) {
        if i as i64 <= self.last_idx {
            return;
        }
        let start = self.last_idx + 1;
        for j in start..=i as i64 {
            let j = j as usize;
            for (k, key) in STATE_KEYS.iter().enumerate() {
                if let Some(arr) = self.states.get_mut(*key) {
                    arr[j] = self.last[k];
                }
            }
        }
        self.last_idx = i as i64;
    }

    fn set_state(
        &mut self,
        t: f64,
        o: f64,
        sh: f64,
        h: f64,
        reloading: bool,
        ssnap: &BTreeMap<String, f64>,
        bsnap: &BuffSnapshot,
    ) {
        let i = self.idx(t);
        self.fill_to(i);
        self.last[ST_OVERG] = o;
        self.last[ST_SHIELD] = sh;
        self.last[ST_HEALTH] = h;
        self.last[ST_TOTAL] = o + sh + h;
        self.last[ST_RELOADING] = if reloading { 1.0 } else { 0.0 };
        self.last[ST_KILLS] = self.kills_count;
        if let Some(arr) = self.states.get_mut("overguard") {
            arr[i] = o;
        }
        if let Some(arr) = self.states.get_mut("shield") {
            arr[i] = sh;
        }
        if let Some(arr) = self.states.get_mut("health") {
            arr[i] = h;
        }
        if let Some(arr) = self.states.get_mut("total") {
            arr[i] = o + sh + h;
        }
        if let Some(arr) = self.states.get_mut("reloading") {
            arr[i] = if reloading { 1.0 } else { 0.0 };
        }
        if let Some(arr) = self.states.get_mut("kills") {
            arr[i] = self.kills_count;
        }
        let existing: Vec<String> = self.status.keys().cloned().collect();
        for k in existing {
            let v = ssnap.get(&k).copied().unwrap_or(0.0);
            if let Some(arr) = self.status.get_mut(&k) {
                arr[i] = v;
            }
        }
        let n = self.n;
        for (k, v) in ssnap {
            let arr = self
                .status
                .entry(k.clone())
                .or_insert_with(|| vec![0.0_f64; n]);
            arr[i] = *v;
        }
        for (j, key) in BUFF_KEYS.iter().enumerate() {
            let arr = self
                .buff_series
                .entry((*key).to_string())
                .or_insert_with(|| vec![0.0_f64; n]);
            arr[i] = bsnap.vals[j];
        }
    }

    pub fn damage(&mut self, t: f64, kind: &str, amount: f64) {
        let i = self.idx(t);
        let n = self.n;
        let arr = self
            .dmg
            .entry(kind.to_string())
            .or_insert_with(|| vec![0.0_f64; n]);
        arr[i] += amount;
    }

    pub fn shot(&mut self, t: f64) {
        let i = self.idx(t);
        self.shots[i] += 1.0;
    }

    pub fn proc_bin(&mut self, t: f64, _kind: &str, amt: f64) {
        let i = self.idx(t);
        self.procs[i] += amt;
    }

    pub fn kill(&mut self, t: f64) {
        self.kills_count += 1.0;
        self.kill_events.push(t);
        let i = self.idx(t);
        if let Some(arr) = self.states.get_mut("kills") {
            arr[i] = self.kills_count;
        }
        self.last[ST_KILLS] = self.kills_count;
    }

    pub fn reload(&mut self, _t: f64, start: f64, end: f64) {
        self.reloads.push(ReloadEvent { start, end });
    }

    pub fn finalize(&mut self) {
        if self.n == 0 {
            return;
        }
        self.fill_to(self.n - 1);
        for map in [&mut self.status, &mut self.buff_series, &mut self.states] {
            for a in map.values_mut() {
                let mut cur = 0.0;
                for i in 0..self.n {
                    if a[i] != 0.0 {
                        cur = a[i];
                    } else {
                        a[i] = cur;
                    }
                }
            }
        }
        let bins = self.t_max.ceil() as usize;
        let mut per_sec = vec![0.0_f64; bins.max(1)];
        for i in 0..self.n {
            let sec_raw = (i as f64 * self.dt).floor();
            let sec = if sec_raw < 0.0 {
                0
            } else if sec_raw as usize >= per_sec.len() {
                per_sec.len() - 1
            } else {
                sec_raw as usize
            };
            for arr in self.dmg.values() {
                per_sec[sec] += arr[i];
            }
        }
        self.dmg_per_sec = per_sec;
    }

    pub fn dmg_per_sec(&self) -> &Vec<f64> {
        &self.dmg_per_sec
    }
}

/* ---------------- results ---------------- */

#[derive(Debug, Clone, Copy, Default)]
pub struct ReloadEvent {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Default)]
pub struct DiscreteResult {
    pub ttk: f64,
    pub rate: f64,
    pub progress: f64,
    pub capped: bool,
    pub t_overguard: Option<f64>,
    pub t_shield: Option<f64>,
    pub kills: f64,
    pub first_ttk: Option<f64>,
    pub arc_start: f64,
    pub arc_avg: f64,
}

#[derive(Debug, Clone)]
pub struct FightSimResult {
    pub runs: usize,
    pub t_max: f64,
    pub mean: Vec<f64>,
    pub p10: Vec<f64>,
    pub p90: Vec<f64>,
    pub kills: f64,
    pub kills_p10: f64,
    pub kills_p90: f64,
    pub ttk: Option<f64>,
    pub first_ttk: Option<f64>,
    pub killed_runs: f64,
    pub steady_ttk: Option<f64>,
    pub steady_rate: f64,
    pub steady_samples: Vec<f64>,
    pub steady_per_run: Vec<Option<f64>>,
    pub procs: HashMap<String, f64>,
    pub reload_events: Vec<ReloadEvent>,
    pub dmg_per_sec: Vec<f64>,
    pub buff_stats: HashMap<String, BuffExt>,
    pub changed_stats: HashMap<String, BuffExt>,
    pub trace: Option<Trace>,
}

struct RunResult {
    killed: bool,
    ttk: Option<f64>,
    capped: bool,
}

struct SessionOpts {
    expected: bool,
    respawn: bool,
    t_max: f64,
    rand: Option<RandSource>,
    trace: Option<Trace>,
    stack0: f64,
    shield_mech: bool,
    max_kills: Option<f64>,
    track_stats: bool,
}

/* ---------------- Session ---------------- */

struct Session<'a> {
    cfg: &'a Config,
    enemy: &'a Value,
    expected: bool,
    respawn: bool,
    t_max: f64,
    rand: RandSource,
    shield_mech: bool,
    max_kills: f64,
    shield_accum: f64,
    shield_last_hit: f64,
    shield_last_update: Option<f64>,
    gate_until: Option<f64>,
    recharge_start: Option<f64>,
    beam: Option<sim::BeamProfile>,
    microwave: bool,
    beam_ramp: f64,
    beam_last_hit: Option<f64>,
    track_stats: bool,
    buff_ext: HashMap<String, BuffExt>,
    trace: Option<Trace>,
    now: f64,
    ended_at: Option<f64>,
    capped: bool,
    o: f64,
    sh: f64,
    h: f64,
    max_o: f64,
    max_sh: f64,
    max_h: f64,
    t_o: Option<f64>,
    t_s: Option<f64>,
    generation: i64,
    status: StackTable,
    cold_freeze_until: Option<f64>,
    heat: Option<HeatState>,
    heat_expired_at: Option<f64>,
    heat_id: i64,
    gas_instances: Vec<GasRef>,
    blasts: Vec<BlastEntry>,
    mk: StackTable,
    kill_buffs: HashMap<String, BuffStack>,
    galv_cc_exps: Vec<f64>,
    shared: HashMap<String, BuffStack>,
    arc_kill: Option<BuffStack>,
    plated: Plated,
    chip_heads_until: f64,
    chip_tails_until: f64,
    chip_history: Vec<ChipShot>,
    enervate: Enervate,
    prev_weak: bool,
    prev_weak_prob: f64,
    heap: MinHeap,
    next_shot: f64,
    ammo_left: f64,
    reloading: bool,
    reload_start: f64,
    reload_end: f64,
    arc_n: f64,
    events: Events,
    damage_totals: HashMap<String, f64>,
    proc_totals: HashMap<String, f64>,
    status_applied: HashMap<String, f64>,
    crit_hits: f64,
    hit_count: f64,
    shots_fired: f64,
    reload_time: f64,
    flare_this_shot: bool,
    flare_shot_chance: f64,
    last_packet: Option<Packet>,
    next_event_id: u64,
}

impl<'a> Session<'a> {
    fn new(cfg: &'a Config, enemy: &'a Value, o: SessionOpts) -> Self {
        let d = &cfg.dyn_cfg;
        let mut kill_buffs = HashMap::new();
        for (key, rule) in [
            ("galvMs", d.galv_ms),
            ("galvCd", d.galv_cd),
            ("galvSc", d.galv_sc),
            ("galvGs", d.galv_gs),
        ] {
            if let Some(r) = rule {
                kill_buffs.insert(
                    key.to_string(),
                    BuffStack {
                        n: 0.0,
                        exp: 0.0,
                        dur: r.dur,
                        max: r.max,
                    },
                );
            }
        }
        let arc_kill = cfg.arc.as_ref().map(|arc| BuffStack {
            n: o.stack0,
            exp: if o.stack0 > 0.0 { arc.dur } else { 0.0 },
            dur: arc.dur,
            max: arc.max,
        });
        let mut shared = HashMap::new();
        if let Some(ar) = &cfg.arc_flare {
            shared.insert(
                "flare".to_string(),
                BuffStack {
                    n: 0.0,
                    exp: 0.0,
                    dur: ar.dur,
                    max: ar.max,
                },
            );
        }
        if let Some(ps) = &cfg.arc_proc_set {
            shared.insert(
                "procSet".to_string(),
                BuffStack {
                    n: 0.0,
                    exp: 0.0,
                    dur: ps.dur,
                    max: ps.cap,
                },
            );
        }
        if let Some(v) = &cfg.arc_voltage {
            shared.insert(
                "voltage".to_string(),
                BuffStack {
                    n: 0.0,
                    exp: 0.0,
                    dur: v.dur,
                    max: v.cap,
                },
            );
        }
        if let Some(cx) = &cfg.arc_crux {
            shared.insert(
                "crux".to_string(),
                BuffStack {
                    n: 0.0,
                    exp: 0.0,
                    dur: cx.dur,
                    max: cx.cap,
                },
            );
        }
        let max_o = sim::get_num(enemy, "overguard");
        let max_sh = sim::get_num(enemy, "shield");
        let max_h = sim::get_num(enemy, "health");
        let beam = cfg.beam;
        let beam_ramp = beam.map(|b| b.ramp_start).unwrap_or(1.0);
        let mut s = Self {
            cfg,
            enemy,
            expected: o.expected,
            respawn: o.respawn,
            t_max: o.t_max,
            rand: o.rand.unwrap_or(RandSource::Fixed(0.5)),
            shield_mech: o.shield_mech,
            max_kills: o.max_kills.unwrap_or(f64::INFINITY),
            shield_accum: 0.0,
            shield_last_hit: f64::NEG_INFINITY,
            shield_last_update: None,
            gate_until: None,
            recharge_start: None,
            beam,
            microwave: false,
            beam_ramp,
            beam_last_hit: None,
            track_stats: o.track_stats,
            buff_ext: HashMap::new(),
            trace: o.trace,
            now: 0.0,
            ended_at: None,
            capped: false,
            o: max_o,
            sh: max_sh,
            h: max_h,
            max_o,
            max_sh,
            max_h,
            t_o: None,
            t_s: None,
            generation: 0,
            status: HashMap::new(),
            cold_freeze_until: None,
            heat: None,
            heat_expired_at: None,
            heat_id: 0,
            gas_instances: Vec::new(),
            blasts: Vec::new(),
            mk: HashMap::new(),
            kill_buffs,
            galv_cc_exps: Vec::new(),
            shared,
            arc_kill,
            plated: Plated {
                start: f64::INFINITY,
                until: f64::NEG_INFINITY,
                bonus: 0.0,
            },
            chip_heads_until: f64::NEG_INFINITY,
            chip_tails_until: f64::NEG_INFINITY,
            chip_history: Vec::new(),
            enervate: Enervate {
                n: 0.0,
                big: 0.0,
                last_inc: f64::NEG_INFINITY,
            },
            prev_weak: false,
            prev_weak_prob: 0.0,
            heap: MinHeap::new(),
            next_shot: 0.0,
            ammo_left: d.mag_capacity.unwrap_or(0.0),
            reloading: false,
            reload_start: 0.0,
            reload_end: 0.0,
            arc_n: 0.0,
            events: Events::default(),
            damage_totals: {
                let mut m = HashMap::new();
                for k in ["direct", "dot", "arcane", "blast", "magnetic"] {
                    m.insert(k.to_string(), 0.0);
                }
                m
            },
            proc_totals: HashMap::new(),
            status_applied: HashMap::new(),
            crit_hits: 0.0,
            hit_count: 0.0,
            shots_fired: 0.0,
            reload_time: 0.0,
            flare_this_shot: false,
            flare_shot_chance: 0.0,
            last_packet: None,
            next_event_id: 0,
        };
        // Constructor reset also sets the trace initial fields; spawn target at 0.
        s.spawn_target(0.0);
        if s.trace.is_some() {
            let ev = s.make_event(0.0, EventKind::Sample, None, 0.0, -1, None);
            s.heap.push(ev);
        }
        s
    }

    fn make_event(
        &mut self,
        t: f64,
        kind: EventKind,
        type_: Option<String>,
        raw: f64,
        generation: i64,
        gas: Option<GasRef>,
    ) -> DotEvent {
        let id = self.next_event_id;
        self.next_event_id += 1;
        DotEvent {
            t,
            kind,
            type_,
            raw,
            active: Rc::new(Cell::new(true)),
            generation,
            gas,
            id,
        }
    }

    fn rand_next(&mut self) -> f64 {
        self.rand.next()
    }

    /* ---------- stack helpers ---------- */
    fn active_status(&self, ty: &str, t: f64) -> f64 {
        active(&self.status, ty, t)
    }

    fn cold_cap(&self) -> f64 {
        if self.o > 0.0 { 4.0 } else { 10.0 }
    }

    fn is_frozen(&self, t: f64) -> bool {
        matches!(self.cold_freeze_until, Some(u) if t < u - EPS)
    }

    /* ---------- optional enemy shield gate / regeneration ---------- */
    fn shield_gate_active(&self, t: f64) -> bool {
        matches!(self.gate_until, Some(u) if t < u - EPS)
    }

    fn integrate_shield_regen(&mut self, from: f64, to: f64) {
        if !(to > from + EPS) || !(self.max_sh > 0.0) {
            return;
        }
        if self.recharge_start.is_none() {
            self.recharge_start = Some(from);
        }
        let rs = self.recharge_start.unwrap();
        let e0 = (from - rs).max(0.0);
        let e1 = (to - rs).max(0.0);
        let lv_raw = sim::get_num(self.enemy, "level");
        let level = if lv_raw != 0.0 { lv_raw } else { 1.0 };
        let pct = shield_recharge_pct_per_sec(level);
        let gain = self.max_sh * pct * shield_recharge_integral(e0, e1);
        self.sh = (self.sh + gain).min(self.max_sh);
        if self.sh >= self.max_sh - EPS {
            self.sh = self.max_sh;
            self.shield_accum = 0.0;
            self.recharge_start = None;
        }
    }

    fn advance_shield(&mut self, t: f64) {
        if !self.shield_mech {
            return;
        }
        let t0 = match self.shield_last_update {
            None => {
                self.shield_last_update = Some(t);
                return;
            }
            Some(v) => v,
        };
        let dt = t - t0;
        self.shield_last_update = Some(t);
        if !(dt > EPS) || !(self.max_sh > 0.0) {
            return;
        }
        if self.sh >= self.max_sh - EPS {
            self.sh = self.max_sh;
            self.shield_accum = 0.0;
            self.recharge_start = None;
            return;
        }
        if self.sh < 0.0 {
            self.sh = 0.0;
        }
        if self.active_status("Magnetic", t0) > EPS {
            return;
        }
        let delay = shield_recharge_delay(self.shield_accum);
        let regen_from = self.shield_last_hit + delay;
        if regen_from >= t - EPS {
            return;
        }
        self.integrate_shield_regen(t0.max(regen_from), t);
    }

    fn take_beam_ramp(&mut self, t: f64) -> f64 {
        let b = match self.beam {
            Some(b) => b,
            None => return 1.0,
        };
        let start = b.ramp_start;
        let f;
        match self.beam_last_hit {
            None => f = start,
            Some(last_hit) => {
                let gap = t - last_hit;
                let mut cur = self.beam_ramp;
                if gap > b.decay_delay + EPS {
                    let dec = ((gap - b.decay_delay) / b.decay_time).min(1.0);
                    cur = (start).max(cur - (cur - start) * dec);
                    f = cur;
                } else {
                    let dt = if self.cfg.rate > 0.0 {
                        gap.min(1.0 / self.cfg.rate)
                    } else {
                        0.0
                    };
                    f = (1.0_f64).min(cur + (1.0 - start) * dt / b.ramp_time);
                }
            }
        }
        self.beam_last_hit = Some(t);
        self.beam_ramp = f;
        f
    }

    fn cleanup(&mut self, t: f64) {
        self.advance_shield(t);
        if let Some(u) = self.cold_freeze_until {
            if t >= u - EPS {
                let exp = t + sim::dur_of(self.cfg, "Cold");
                self.status
                    .insert("Cold".to_string(), vec![StackEntry { amt: 3.0, exp }]);
                self.cold_freeze_until = None;
            }
        }
        let keys: Vec<String> = self.status.keys().cloned().collect();
        for k in keys {
            prune(&mut self.status, &k, t);
        }
        if let Some(h) = self.heat {
            if t > h.expiry + EPS {
                self.heat_expired_at = Some(h.expiry);
                self.heat = None;
            }
        }
        for key in ["galvMs", "galvCd", "galvSc", "galvGs"] {
            if let Some(b) = self.kill_buffs.get_mut(key) {
                while b.n > 0.0 && t >= b.exp - EPS {
                    b.n -= 1.0;
                    b.exp += b.dur;
                    if b.n <= 0.0 {
                        b.exp = 0.0;
                    }
                }
            }
        }
        if let Some(b) = self.arc_kill.as_mut() {
            while b.n > 0.0 && t >= b.exp - EPS {
                b.n -= 1.0;
                b.exp += b.dur;
                if b.n <= 0.0 {
                    b.exp = 0.0;
                }
            }
        }
        for b in self.shared.values_mut() {
            if b.n > 0.0 && t >= b.exp - EPS {
                b.n = 0.0;
                b.exp = 0.0;
            }
        }
        if !self.galv_cc_exps.is_empty() {
            self.galv_cc_exps.retain(|e| *e > t + EPS);
        }
        for g in &self.gas_instances {
            let mut gb = g.borrow_mut();
            if gb.exp <= t + EPS {
                gb.active = false;
            }
        }
        self.gas_instances.retain(|g| {
            let gb = g.borrow();
            gb.active && gb.exp > t + EPS
        });
    }

    fn heat_active(&self, t: f64) -> bool {
        matches!(self.heat, Some(h) if t <= h.expiry + EPS)
    }

    fn unique_status_count(&self, t: f64) -> f64 {
        let mut u = 0.0;
        if self.microwave {
            u += 1.0;
        }
        for k in TYPES {
            if k == "Heat" {
                if self.heat_active(t) {
                    u += 1.0;
                }
            } else if k == "Cold" {
                if self.is_frozen(t) || self.active_status("Cold", t) > EPS {
                    u += 1.0;
                }
            } else if k == "Blast" {
                if self.blasts.iter().any(|b| b.ev.active.get()) {
                    u += 1.0;
                }
            } else if self.active_status(k, t) > EPS {
                u += 1.0;
            }
        }
        u
    }

    fn heat_armor_factor(&self, t: f64) -> f64 {
        let dur_mult = if self.cfg.dur_mult != 0.0 {
            self.cfg.dur_mult
        } else {
            1.0
        };
        if let Some(h) = &self.heat {
            if t <= h.expiry + EPS {
                let steps = ((t - h.ramp_start) / (0.5 * dur_mult) + EPS)
                    .floor()
                    .min(4.0)
                    .max(0.0);
                return 0.5_f64.powf(steps / 4.0);
            }
        }
        if let Some(ex) = self.heat_expired_at {
            let el = t - ex;
            if el < 6.0 * dur_mult {
                let done = (el / (1.5 * dur_mult) + EPS).floor().min(4.0);
                return 0.5_f64.powf((4.0 - done) / 4.0);
            }
        }
        1.0
    }

    /* ---------- player dynamic stats ---------- */
    fn chip_active_probs(&self, t: f64) -> ChipProbs {
        let Some(chip) = &self.cfg.arc_chip else {
            return ChipProbs::default();
        };
        if self.expected {
            let dur = chip.dur;
            let mut ph = 0.0;
            let mut pt = 0.0;
            for s in &self.chip_history {
                if s.t + dur > t + EPS {
                    ph = 1.0 - (1.0 - ph) * (1.0 - s.p_h);
                    pt = 1.0 - (1.0 - pt) * (1.0 - s.p_t);
                }
            }
            return ChipProbs {
                p_head: ph,
                p_tail: pt,
            };
        }
        ChipProbs {
            p_head: if self.chip_heads_until > t + EPS {
                1.0
            } else {
                0.0
            },
            p_tail: if self.chip_tails_until > t + EPS {
                1.0
            } else {
                0.0
            },
        }
    }

    fn player_stats(&self, t: f64) -> PlayerStats {
        let cfg = self.cfg;
        let d = &cfg.dyn_cfg;
        let mut p_ms = d.p_base;
        if cfg.melee {
            p_ms = 1.0;
        } else if !cfg.melee && d.allow_ms {
            let mut dyn_ms = 0.0;
            if let Some(b) = self.kill_buffs.get("galvMs") {
                dyn_ms += b.n * d.ms_per_galv;
            }
            if let Some(b) = self.shared.get("procSet") {
                if let Some(ps) = &cfg.arc_proc_set {
                    dyn_ms += b.n * ps.per_ms;
                }
            }
            if let Some(b) = self.shared.get("voltage") {
                if let Some(v) = &cfg.arc_voltage {
                    dyn_ms += b.n * v.per_ms;
                }
            }
            p_ms += d.ms0 * dyn_ms;
        }
        let galv_cc_n = self.galv_cc_exps.len() as f64;
        let mut sc_pct = d.sc_static_pct;
        if let Some(b) = self.kill_buffs.get("galvSc") {
            sc_pct += b.n * d.sc_per_galv;
        }
        if let Some(b) = self.shared.get("crux") {
            if let Some(cx) = &d.arc_crux {
                sc_pct += b.n * cx.per_sc;
            }
        }
        let sc = (d.sc0 * (1.0 + sc_pct)).max(0.0);
        let mut gs = d.gs_static;
        if let Some(b) = self.kill_buffs.get("galvGs") {
            gs += b.n * d.gs_per_galv;
        }
        let chip = self.chip_active_probs(t);
        let enervate_bonus = if cfg.arc_crit.is_some() && !self.expected {
            self.enervate.n * cfg.arc_crit.as_ref().map(|c| c.bonus).unwrap_or(0.0)
        } else {
            0.0
        };
        let chip_cc = cfg
            .arc_chip
            .as_ref()
            .map(|c| chip.p_head * c.cc_per)
            .unwrap_or(0.0);
        let chip_cm = cfg
            .arc_chip
            .as_ref()
            .map(|c| chip.p_tail * c.cm_per)
            .unwrap_or(0.0);
        let cc_body = d.cc_static + galv_cc_n * d.cc_per_galv + chip_cc + enervate_bonus;
        let cc_wp = d.cc_wp_static + galv_cc_n * d.cc_per_galv + chip_cc + enervate_bonus;
        let mut cm = d.cm_static;
        if let Some(b) = self.kill_buffs.get("galvCd") {
            cm += b.n * d.cm_per_galv;
        }
        if let Some(b) = self.shared.get("procSet") {
            if let Some(ps) = &cfg.arc_proc_set {
                cm += b.n * d.cm0 * ps.per_cd;
            }
        }
        if cfg.arc_chip.is_some() {
            cm += chip_cm;
        }
        if cfg.arc_doughty != 0.0 && d.doughty_rank != 0.0 {
            cm = d.cm_static - cfg.arc_doughty
                + 50.0_f64.min(
                    sim::js_round((d.puncture_share) * (sc * 100.0) * 0.1 * d.doughty_rank * 10.0)
                        / 10.0,
                );
            if let Some(b) = self.kill_buffs.get("galvCd") {
                cm += b.n * d.cm_per_galv;
            }
            if let Some(b) = self.shared.get("procSet") {
                if let Some(ps) = &cfg.arc_proc_set {
                    cm += b.n * d.cm0 * ps.per_cd;
                }
            }
            if cfg.arc_chip.is_some() {
                cm += chip_cm;
            }
        }
        let cold_stacks = if self.is_frozen(t) {
            10.0
        } else {
            self.active_status("Cold", t)
        };
        let cold_bonus = if self.is_frozen(t) {
            1.0
        } else {
            sim::cold_bonus(cold_stacks)
        };
        let shiver_bonus = cfg
            .arc_shiver
            .as_ref()
            .map(|sh| sh.per * cold_stacks)
            .unwrap_or(0.0);
        let mult_shiver = if cfg.arc_shiver.as_ref().map(|sh| sh.mult).unwrap_or(false) {
            shiver_bonus
        } else {
            0.0
        };
        let mut additive = 0.0;
        if let Some(b) = &self.arc_kill {
            additive += b.n * cfg.arc.as_ref().map(|a| a.per).unwrap_or(0.0);
        }
        if let Some(sh) = &cfg.arc_shiver {
            if !sh.mult {
                additive += shiver_bonus;
            }
        }
        if let Some(b) = self.shared.get("flare") {
            additive += b.n * cfg.arc_flare.as_ref().map(|f| f.per).unwrap_or(0.0);
        }
        if self.plated.until > t + EPS && t >= self.plated.start - EPS {
            additive += self.plated.bonus;
        }
        let mut ammo_eff = d.ammo_eff_static;
        if let Some(b) = self.shared.get("crux") {
            if let Some(cx) = &d.arc_crux {
                ammo_eff += b.n * cx.per_ammo;
            }
        }
        ammo_eff = (ammo_eff).min(0.75).max(0.0);
        let reload_denom = d.reload_denom_base
            + if let (Some(b), Some(v)) = (self.shared.get("voltage"), &cfg.arc_voltage) {
                b.n * v.per_rl
            } else {
                0.0
            };
        let reload = (d.reload_base / reload_denom.max(0.05)).max(0.0);
        let ammo_base = if cfg.ammo_base != 0.0 {
            cfg.ammo_base
        } else {
            1.0
        };
        PlayerStats {
            multishot: (p_ms).max(0.0),
            cc_body,
            cc_wp,
            cm,
            cold_bonus,
            cold_stacks,
            frozen: self.is_frozen(t),
            shiver_bonus,
            mult_shiver,
            additive,
            sc,
            p: sc,
            gs,
            chip,
            ammo_cost: ammo_base * (1.0 - ammo_eff).max(0.25),
            reload,
        }
    }

    fn multiplier_dot(&self, p: &PlayerStats) -> f64 {
        let cfg = self.cfg;
        if cfg.arc_shiver.as_ref().map(|s| s.mult).unwrap_or(false) {
            return 1.0 + p.shiver_bonus;
        }
        if p.additive > 0.0 {
            return (1.0 + cfg.dmg_b + p.additive).max(0.0) / (1.0 + cfg.dmg_b).max(1e-9);
        }
        1.0
    }

    fn target_state(&self, t: f64, p: &PlayerStats) -> TargetState {
        let cfg = self.cfg;
        let a_armor = sim::get_num(self.enemy, "armor");
        let punc = self.active_status("Puncture", t);
        let viral = self.active_status("Viral", t);
        let mag = self.active_status("Magnetic", t);
        let corr = self.active_status("Corrosive", t);
        let arm_e = if a_armor > 0.0 {
            sim::armor_factor(a_armor * (1.0 - sim::corr_strip(corr)) * self.heat_armor_factor(t))
        } else {
            1.0
        };
        let u = self.unique_status_count(t);
        let p_max = if cfg.p_max != 0.0 { cfg.p_max } else { 5.0 };
        let pun_cc = sim::puncture_cc(punc, p_max);
        let cc_body_raw = p.cc_body + pun_cc;
        let cc_wp_raw = p.cc_wp + pun_cc;
        let cm = p.cm;
        let cold = p.cold_bonus;
        let arc_crit = cfg.arc_crit.as_ref();
        let vig = cfg.vig_p;
        let crit_at = |cc_raw: f64| -> CritAt {
            let eff = sim::cc_eff_opt(arc_crit, cc_raw);
            let pc = sim::hit_crit_prob(cc_raw, arc_crit);
            let mult = 1.0 + (eff + vig * pc) * (cm - 1.0 + cold);
            CritAt {
                cc: cc_raw,
                eff,
                pc,
                mult,
            }
        };
        let cb = crit_at(cc_body_raw);
        let cw = crit_at(cc_wp_raw);
        let wr = cfg.weak_rate;
        let crit_e = (1.0 - wr) * cb.mult + wr * cw.mult;
        let crit_direct = (1.0 - wr) * cb.mult + wr * cfg.wp_mult * cw.mult;
        TargetState {
            punc,
            viral,
            mag,
            corr,
            arm_e,
            u,
            pun_cc,
            viral_e: sim::viral_mult(viral),
            mag_e: sim::viral_mult(mag),
            cc_body_raw,
            cc_wp_raw,
            cc_body_eff: cb,
            cc_wp_eff: cw,
            cm,
            cold_bonus: cold,
            crit_e,
            crit_direct,
            unique_statuses: u,
        }
    }

    /* ---------- packet damage ---------- */
    fn add_raw_to(
        &self,
        pkt: &mut Packet,
        raw: f64,
        ty: &str,
        tru: bool,
        armor: bool,
        st: &TargetState,
        _t: f64,
        out_mult: f64,
    ) {
        if !(raw > 0.0) {
            return;
        }
        let cfg = self.cfg;
        let surge = if cfg.arc_surge_mult != 0.0 {
            cfg.arc_surge_mult
        } else {
            1.0
        };
        let raw = raw * surge * out_mult;
        let m = if tru { 1.0 } else { enemy_mod(self.enemy, ty) };
        let fort = cfg.arc_fortifier.as_ref().map(|f| f.mult).unwrap_or(1.0);
        pkt.o += raw * st.mag_e * fort;
        let h = raw * m * if armor { st.arm_e } else { 1.0 } * st.viral_e;
        if ty == "Toxin" {
            pkt.h_tox += h;
        } else {
            pkt.s += raw * m * st.mag_e;
            pkt.h_non += h;
        }
    }

    fn output_mult(&self, _t: f64, p: &PlayerStats, shot_out: f64) -> f64 {
        let fm = if let Some(fm) = self.cfg.arc_frozen_mult {
            1.0 + (fm - 1.0) * if p.frozen { 1.0 } else { 0.0 }
        } else {
            1.0
        };
        shot_out * fm
    }

    fn direct_packet(&self, p: &PlayerStats, t: f64, st: &TargetState, opts: DirectOpts) -> Packet {
        let cfg = self.cfg;
        let mut pkt = Packet::default();
        let shot_out = match opts.shot_out {
            Some(v) if v != 0.0 => v,
            _ => 1.0,
        };
        let out_mult = self.output_mult(t, p, shot_out);
        let weight = opts.weight.unwrap_or(1.0);
        let f = if cfg.sum_a > 0.0 {
            ((cfg.sum_a + cfg.b0 * (p.gs * st.u + p.additive)) / cfg.sum_a) * (1.0 + p.mult_shiver)
        } else {
            1.0
        };
        let crit = if let Some(fc) = opts.fixed_crit {
            fc
        } else if let Some(cm) = opts.crit_mult {
            cm * if opts.is_wp && opts.wp.unwrap_or(0.0) != 0.0 {
                opts.wp.unwrap()
            } else {
                1.0
            }
        } else {
            st.crit_direct
        };
        for (i, k) in TYPES.iter().enumerate() {
            if !(cfg.a[i] > 0.0) {
                continue;
            }
            self.add_raw_to(
                &mut pkt,
                weight * cfg.a[i] * f * crit * cfg.fm,
                k,
                false,
                true,
                st,
                t,
                out_mult,
            );
        }
        pkt
    }

    fn record_damage(&mut self, t: f64, source: &str, dealt: f64) {
        if !(dealt > 0.0) {
            return;
        }
        *self.damage_totals.entry(source.to_string()).or_insert(0.0) += dealt;
        if let Some(tr) = self.trace.as_mut() {
            tr.damage(t, source, dealt);
        }
    }

    fn apply_packet(&mut self, pkt: Packet, t: f64, meta: ApplyMeta) -> bool {
        self.advance_shield(t);
        let before = self.o + self.sh + self.h;
        let mut carry = 1.0;
        let mut broke_pools: Vec<f64> = Vec::new();
        if self.o > 0.0 && pkt.o > 0.0 {
            let ro = pkt.o;
            if ro <= self.o + EPS {
                self.o = (self.o - ro).max(0.0);
                carry = 0.0;
                if self.o <= EPS {
                    self.o = 0.0;
                    if self.max_o > 0.0 {
                        broke_pools.push(self.max_o);
                    }
                }
            } else {
                if self.o > EPS {
                    broke_pools.push(self.max_o);
                }
                carry = (ro - self.o) / ro;
                self.o = 0.0;
                self.t_o = Some(t);
            }
        }
        if carry > 0.0 {
            let byp = carry * pkt.h_tox;
            let non_tox = carry * pkt.h_non;
            let gated = meta.gated && self.shield_mech && self.max_sh > 0.0;
            let bypass_frac = if meta.weak {
                1.0
            } else {
                meta.gate_bypass.unwrap_or(0.0)
            };
            let gate_mult = shield_gate_multiplier(bypass_frac, SHIELD_GATE_LEAK);
            let hd: f64;
            if self.sh > 0.0 && pkt.s > 0.0 {
                let rs = carry * pkt.s;
                if rs <= self.sh + EPS {
                    self.sh = (self.sh - rs).max(0.0);
                    self.shield_accum = (2.0_f64).min(self.shield_accum + rs / self.max_sh);
                    self.shield_last_hit = t;
                    self.recharge_start = None;
                    hd = byp;
                    if self.sh <= EPS {
                        self.sh = 0.0;
                        self.shield_accum = self.shield_accum.max(2.0);
                        if self.max_sh > 0.0 {
                            broke_pools.push(self.max_sh);
                            if gated {
                                let base = self.gate_until.unwrap_or(f64::NEG_INFINITY);
                                self.gate_until = Some(base.max(t + SHIELD_GATE_DURATION));
                            }
                        }
                    }
                } else {
                    let absorbed = self.sh;
                    let c2 = (rs - absorbed) / rs;
                    if absorbed > 0.0 && self.max_sh > 0.0 {
                        self.shield_accum =
                            (2.0_f64).min(self.shield_accum + absorbed / self.max_sh);
                        self.shield_last_hit = t;
                        self.recharge_start = None;
                    }
                    self.sh = 0.0;
                    self.t_s = Some(t);
                    self.shield_accum = self.shield_accum.max(2.0);
                    if self.max_sh > 0.0 {
                        broke_pools.push(self.max_sh);
                    }
                    let mut mult = 1.0;
                    if gated {
                        let base = self.gate_until.unwrap_or(f64::NEG_INFINITY);
                        self.gate_until = Some(base.max(t + SHIELD_GATE_DURATION));
                        mult = gate_mult;
                    }
                    hd = byp + non_tox * c2 * mult;
                }
            } else {
                let mult = if gated && self.shield_gate_active(t) {
                    gate_mult
                } else {
                    1.0
                };
                hd = byp + non_tox * mult;
            }
            if hd >= self.h - EPS {
                self.h = 0.0;
                let source = meta
                    .source
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("direct")
                    .to_string();
                self.record_damage(t, &source, before - (self.o + self.sh));
                self.on_kill(t, meta.weak);
                return true;
            }
            self.h -= hd;
        }
        let source = meta
            .source
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("direct")
            .to_string();
        self.record_damage(t, &source, before - (self.o + self.sh + self.h));
        if !broke_pools.is_empty() && meta.layer_break {
            let mag_stacks = (10.0_f64).min(self.active_status("Magnetic", t));
            if mag_stacks > 0.0 {
                for pool in broke_pools {
                    self.magnetic_break(pool, mag_stacks, t);
                }
            }
        }
        false
    }

    fn magnetic_break(&mut self, pool: f64, stacks: f64, t: f64) {
        if !(pool > 0.0) || !(stacks > 0.0) {
            return;
        }
        let cfg = self.cfg;
        let sdmg = 1.0 + cfg.sdmg;
        let elec = 1.0 + cfg.raw_el_bonus[sim::ti("Electricity")];
        let per_tick = 0.005 * pool * stacks * elec * sdmg * sdmg * cfg.fm * cfg.fm;
        let n_ticks = sim::ticks_of(cfg, "Electricity");
        if n_ticks <= 0.0 {
            return;
        }
        let dur = sim::dur_of(cfg, "Electricity");
        add_stack(&mut self.status, "Electricity", 1.0, t, dur, f64::INFINITY);
        let delay = sim::dot_info("Electricity").map(|d| d.delay).unwrap_or(0.0);
        let n_i = n_ticks as i64;
        for i in 0..n_i {
            let ev = self.make_event(
                t + delay + i as f64,
                EventKind::Dot,
                Some("__magElectric".to_string()),
                per_tick,
                self.generation,
                None,
            );
            self.heap.push(ev);
        }
        if let Some(tr) = self.trace.as_mut() {
            tr.proc_bin(t, "__magnetic", 0.0);
        }
    }

    fn on_kill(&mut self, t: f64, weak: bool) {
        let arc_n = self.arc_kill.as_ref().map(|b| b.n).unwrap_or(0.0);
        let generation = self.generation;
        self.events.kills.push(KillEv {
            t,
            weak,
            generation,
            arc_n,
        });
        if let Some(tr) = self.trace.as_mut() {
            tr.kill(t);
        }
        for key in ["galvMs", "galvCd", "galvSc", "galvGs"] {
            if let Some(b) = self.kill_buffs.get_mut(key) {
                b.n = b.max.min(b.n + 1.0);
                b.exp = t + b.dur;
            }
        }
        if weak {
            if let Some(rule) = self.cfg.dyn_cfg.galv_cc {
                self.galv_cc_exps.push(t + rule.dur);
                if self.galv_cc_exps.len() as f64 > rule.max {
                    self.galv_cc_exps.remove(0);
                }
            }
        }
        let weak_only = self.cfg.arc.as_ref().map(|a| a.weak_only).unwrap_or(false);
        if let Some(b) = self.arc_kill.as_mut() {
            if !weak_only || weak {
                b.n = b.max.min(b.n + 1.0);
                b.exp = t + b.dur;
            }
        }
        if self.respawn {
            self.spawn_target(t);
        } else {
            self.ended_at = Some(t);
            self.capped = false;
        }
    }

    fn spawn_target(&mut self, t: f64) {
        self.generation += 1;
        self.o = self.max_o;
        self.sh = self.max_sh;
        self.h = self.max_h;
        self.t_o = None;
        self.t_s = None;
        self.status = HashMap::new();
        self.mk = HashMap::new();
        self.cold_freeze_until = None;
        self.heat = None;
        self.heat_expired_at = None;
        self.gas_instances = Vec::new();
        self.blasts = Vec::new();
        self.shield_accum = 0.0;
        self.shield_last_hit = f64::NEG_INFINITY;
        self.gate_until = None;
        self.recharge_start = None;
        self.shield_last_update = Some(t);
        self.microwave = false;
        self.beam_ramp = self.beam.map(|b| b.ramp_start).unwrap_or(1.0);
        self.beam_last_hit = None;
    }

    fn layer_snapshot(&mut self, t: f64) {
        if self.trace.is_none() {
            return;
        }
        let ss = self.status_snapshot(t);
        let bs = self.buff_snapshot(t);
        let reloading = self.reloading;
        let o = self.o;
        let sh = self.sh;
        let h = self.h;
        if let Some(tr) = self.trace.as_mut() {
            tr.set_state(t, o, sh, h, reloading, &ss, &bs);
        }
    }

    /* ---------- statuses / procs ---------- */
    fn add_heat_proc(
        &mut self,
        amt: f64,
        t: f64,
        crit_mult: f64,
        p: &PlayerStats,
        proc_scale: f64,
    ) {
        if !(amt > EPS) {
            return;
        }
        let cfg = self.cfg;
        let heat_k = sim::dot_info("Heat").map(|d| d.k).unwrap_or(0.5);
        let raw_snap = heat_k
            * cfg.mod_base
            * proc_scale
            * (1.0 + cfg.proc_bonus[sim::ti("Heat")])
            * crit_mult
            * cfg.fm
            * cfg.fm
            * (1.0 + cfg.sdmg)
            * self.multiplier_dot(p)
            * amt;
        let was_active = self.heat_active(t);
        let dur = sim::dur_of(cfg, "Heat");
        if !was_active {
            self.heat_expired_at = None;
            self.heat_id += 1;
            let id = self.heat_id;
            let next_tick = t + 1.0;
            self.heat = Some(HeatState {
                id,
                tick_dmg: raw_snap,
                expiry: t + dur,
                next_tick,
                ramp_start: t,
                stacks: 0.0,
            });
            let generation = self.generation;
            let ev = self.make_event(next_tick, EventKind::Heat, None, 0.0, generation, None);
            self.heap.push(ev);
        } else if let Some(h) = self.heat.as_mut() {
            h.tick_dmg += raw_snap;
            h.expiry = h.expiry.max(t + dur);
        }
        if let Some(h) = self.heat.as_mut() {
            h.stacks += amt;
        }
        add_stack(&mut self.status, "Heat", amt, t, dur, f64::INFINITY);
    }

    fn process_heat_tick(&mut self, ev: &DotEvent, t: f64) -> bool {
        let h = match self.heat {
            Some(h) => h,
            None => return false,
        };
        if !ev.active.get() || ev.generation != self.generation {
            return false;
        }
        if (h.next_tick - ev.t).abs() > 1e-6 {
            return false;
        }
        if t > h.expiry + EPS {
            return false;
        }
        let p = self.player_stats(t);
        let st = self.target_state(t, &p);
        let mut pkt = Packet::default();
        let out = self.output_mult(t, &p, 1.0);
        self.add_raw_to(&mut pkt, h.tick_dmg, "Heat", false, true, &st, t, out);
        if let Some(hh) = self.heat.as_mut() {
            hh.next_tick += 1.0;
        }
        let killed = self.apply_packet(
            pkt,
            t,
            ApplyMeta {
                weak: false,
                source: Some("dot".to_string()),
                ..ApplyMeta::new()
            },
        );
        if killed {
            return true;
        }
        if let Some(hh) = self.heat {
            if hh.next_tick <= hh.expiry + EPS {
                let generation = self.generation;
                let ev =
                    self.make_event(hh.next_tick, EventKind::Heat, None, 0.0, generation, None);
                self.heap.push(ev);
            }
        }
        false
    }

    fn schedule_dot_instance(
        &mut self,
        ty: &str,
        amt: f64,
        t: f64,
        crit_mult: f64,
        p: &PlayerStats,
        proc_scale: f64,
    ) {
        if !(amt > EPS) {
            return;
        }
        let cfg = self.cfg;
        let Some(d) = sim::dot_info(ty) else {
            return;
        };
        let raw_snap = d.k
            * cfg.mod_base
            * proc_scale
            * (1.0 + cfg.proc_bonus[sim::ti(ty)])
            * crit_mult
            * cfg.fm
            * cfg.fm
            * (1.0 + cfg.sdmg)
            * self.multiplier_dot(p)
            * amt;
        let n_ticks = sim::ticks_of(cfg, ty);
        if ty == "Gas" {
            let dur = sim::dur_of(cfg, "Gas");
            let g: GasRef = Rc::new(RefCell::new(GasInst {
                active: true,
                exp: t + dur,
            }));
            self.gas_instances.retain(|x| {
                let xb = x.borrow();
                xb.active && xb.exp > t + EPS
            });
            while self.gas_instances.len() >= 10 {
                let old = self.gas_instances.remove(0);
                old.borrow_mut().active = false;
            }
            self.gas_instances.push(g.clone());
            let n_i = n_ticks as i64;
            let generation = self.generation;
            for i in 0..n_i {
                let ev = self.make_event(
                    t + d.delay + i as f64,
                    EventKind::Dot,
                    Some(ty.to_string()),
                    raw_snap,
                    generation,
                    Some(g.clone()),
                );
                self.heap.push(ev);
            }
            return;
        }
        let n_i = n_ticks as i64;
        let generation = self.generation;
        for i in 0..n_i {
            let ev = self.make_event(
                t + d.delay + i as f64,
                EventKind::Dot,
                Some(ty.to_string()),
                raw_snap,
                generation,
                None,
            );
            self.heap.push(ev);
        }
    }

    fn add_blast_proc(
        &mut self,
        amt: f64,
        t: f64,
        crit_mult: f64,
        p: &PlayerStats,
        proc_scale: f64,
    ) {
        if !(amt > EPS) {
            return;
        }
        let cfg = self.cfg;
        let raw = sim::BLAST_K
            * cfg.mod_base
            * proc_scale
            * (1.0 + cfg.proc_bonus[sim::ti("Blast")])
            * crit_mult
            * cfg.fm
            * cfg.fm
            * (1.0 + cfg.sdmg)
            * self.multiplier_dot(p)
            * amt;
        let pending_amt: f64 = self
            .blasts
            .iter()
            .filter(|b| b.ev.active.get())
            .map(|b| b.amt)
            .sum();
        if pending_amt + amt >= 10.0 - 1e-9 {
            let mut all_raw = raw;
            for b in &self.blasts {
                if b.ev.active.get() {
                    all_raw += b.raw;
                    b.ev.active.set(false);
                }
            }
            self.blasts.clear();
            self.status.insert("Blast".to_string(), Vec::new());
            let p2 = self.player_stats(t);
            let st2 = self.target_state(t, &p2);
            let mut pkt = Packet::default();
            let out = self.output_mult(t, &p2, 1.0);
            self.add_raw_to(&mut pkt, all_raw, "Blast", false, true, &st2, t, out);
            self.apply_packet(
                pkt,
                t,
                ApplyMeta {
                    weak: false,
                    source: Some("blast".to_string()),
                    ..ApplyMeta::new()
                },
            );
            return;
        }
        let dur = sim::dur_of(cfg, "Blast");
        let generation = self.generation;
        let ev = self.make_event(t + dur, EventKind::Blast, None, raw, generation, None);
        self.blasts.push(BlastEntry {
            raw,
            amt,
            ev: ev.clone(),
        });
        add_stack(&mut self.status, "Blast", amt, t, dur, 10.0);
        self.heap.push(ev);
    }

    fn add_cold_stacks(&mut self, amt: f64, t: f64) {
        if !(amt > EPS) {
            return;
        }
        if self.is_frozen(t) {
            return;
        }
        let cap = self.cold_cap();
        let dur = sim::dur_of(self.cfg, "Cold");
        add_stack(&mut self.status, "Cold", amt, t, dur, cap);
        if cap >= 10.0 && !self.is_frozen(t) && self.active_status("Cold", t) >= 10.0 - EPS {
            self.status.insert("Cold".to_string(), Vec::new());
            let dm = if self.cfg.dur_mult != 0.0 {
                self.cfg.dur_mult
            } else {
                1.0
            };
            self.cold_freeze_until = Some(t + 3.0 * dm);
        }
    }

    fn apply_status(
        &mut self,
        ty: &str,
        amt: f64,
        t: f64,
        crit_mult: f64,
        p: &PlayerStats,
        meta: ProcMeta,
    ) -> bool {
        if !(amt > EPS) {
            return false;
        }
        self.advance_shield(t);
        let cfg = self.cfg;
        let proc_scale = meta.proc_scale;
        if ty == "Cold" {
            if self.is_frozen(t) {
                return false;
            }
            self.add_cold_stacks(amt, t);
        } else if ty == "Heat" {
            self.add_heat_proc(amt, t, crit_mult, p, proc_scale);
        } else if ty == "Blast" {
            self.add_blast_proc(amt, t, crit_mult, p, proc_scale);
        } else if sim::dot_info(ty).is_some() {
            let dur = sim::dur_of(cfg, ty);
            add_stack(&mut self.status, ty, amt, t, dur, types_cap(ty));
            self.schedule_dot_instance(ty, amt, t, crit_mult, p, proc_scale);
        } else {
            let cap = if ty == "Puncture" {
                if cfg.p_max != 0.0 { cfg.p_max } else { 5.0 }
            } else {
                types_cap(ty)
            };
            let dur = sim::dur_of(cfg, ty);
            add_stack(&mut self.status, ty, amt, t, dur, cap);
        }
        if !meta.no_arcane {
            if let Some(ps) = &cfg.arc_proc_set {
                if ty == ps.trigger {
                    self.add_shared("procSet", amt, t);
                }
            }
            if cfg.arc_voltage.is_some() && ty == "Electricity" {
                self.add_shared("voltage", amt, t);
            }
            if cfg.arc_flare.is_some() && ty == "Heat" && !self.flare_this_shot {
                let add = if self.expected {
                    self.flare_shot_chance
                } else {
                    1.0
                };
                if add > 0.0 {
                    self.add_shared("flare", add, t);
                    self.flare_this_shot = true;
                }
            }
        }
        if let Some(cryo) = &cfg.arc_cryo {
            if ty == "Puncture" {
                self.add_cold_stacks(cryo.stacks * amt, t);
            }
        }
        if cfg.arc_flat > 0.0 && amt > EPS && !meta.no_arcane {
            let p2 = self.player_stats(t);
            let st2 = self.target_state(t, &p2);
            let mut pkt = Packet::default();
            let out = self.output_mult(t, &p2, 1.0);
            let raw = cfg.arc_flat * cfg.fm * amt;
            self.add_raw_to(&mut pkt, raw, ty, false, true, &st2, t, out);
            if self.apply_packet(
                pkt,
                t,
                ApplyMeta {
                    weak: false,
                    source: Some("arcane".to_string()),
                    ..ApplyMeta::new()
                },
            ) {
                return true;
            }
        }
        *self.status_applied.entry(ty.to_string()).or_insert(0.0) += amt;
        false
    }

    fn add_shared(&mut self, key: &str, amt: f64, t: f64) {
        if let Some(b) = self.shared.get_mut(key) {
            if b.n > 0.0 && t >= b.exp - EPS {
                b.n = 0.0;
            }
            b.n = b.max.min(b.n + amt);
            b.exp = t + b.dur;
        }
    }

    fn status_snapshot(&self, t: f64) -> BTreeMap<String, f64> {
        let mut out = BTreeMap::new();
        if self.microwave {
            out.insert("Microwave".to_string(), 1.0);
        }
        for k in TYPES {
            let v = if k == "Heat" {
                if self.heat_active(t) {
                    self.heat.map(|h| h.stacks.max(1.0)).unwrap_or(1.0)
                } else {
                    0.0
                }
            } else if k == "Cold" {
                if self.is_frozen(t) {
                    10.0
                } else {
                    self.active_status("Cold", t)
                }
            } else if k == "Blast" {
                self.blasts.iter().filter(|b| b.ev.active.get()).count() as f64
            } else {
                self.active_status(k, t)
            };
            if v > 1e-9 {
                out.insert(k.to_string(), v);
            }
        }
        out
    }

    fn buff_snapshot(&self, t: f64) -> BuffSnapshot {
        let shared_val = |key: &str| -> f64 {
            match self.shared.get(key) {
                Some(b) if b.n <= 0.0 || t < b.exp => b.n,
                _ => 0.0,
            }
        };
        let plated = if t >= self.plated.start - EPS && t < self.plated.until - EPS {
            self.plated.bonus
        } else {
            0.0
        };
        BuffSnapshot {
            vals: [
                self.enervate.n,
                self.kill_buffs.get("galvGs").map(|b| b.n).unwrap_or(0.0),
                self.galv_cc_exps.len() as f64,
                self.kill_buffs.get("galvMs").map(|b| b.n).unwrap_or(0.0),
                self.kill_buffs.get("galvSc").map(|b| b.n).unwrap_or(0.0),
                self.kill_buffs.get("galvCd").map(|b| b.n).unwrap_or(0.0),
                self.arc_kill.map(|b| b.n).unwrap_or(0.0),
                shared_val("flare"),
                shared_val("procSet"),
                shared_val("voltage"),
                shared_val("crux"),
                plated,
                if self.chip_heads_until > t + EPS {
                    1.0
                } else {
                    0.0
                },
                if self.chip_tails_until > t + EPS {
                    1.0
                } else {
                    0.0
                },
            ],
        }
    }

    fn observe_buff_stats(&mut self, t: f64) {
        if !self.track_stats {
            return;
        }
        let b = self.buff_snapshot(t);
        for (i, key) in BUFF_KEYS.iter().enumerate() {
            let v = b.vals[i];
            if let Some(e) = self.buff_ext.get_mut(*key) {
                if v < e.min {
                    e.min = v;
                }
                if v > e.max {
                    e.max = v;
                }
            } else {
                self.buff_ext
                    .insert((*key).to_string(), BuffExt { min: v, max: v });
            }
        }
    }

    fn apply_proc(
        &mut self,
        ty: &str,
        amt: f64,
        t: f64,
        crit_mult: f64,
        p: &PlayerStats,
        meta: ProcMeta,
    ) -> bool {
        *self.proc_totals.entry(ty.to_string()).or_insert(0.0) += amt;
        if let Some(tr) = self.trace.as_mut() {
            tr.proc_bin(t, ty, amt);
        }
        self.apply_status(ty, amt, t, crit_mult, p, meta)
    }

    /* ---------- damage event processing ---------- */
    fn process_dot_event(&mut self, ev: &DotEvent, t: f64) -> bool {
        if !ev.active.get() || ev.generation != self.generation {
            return false;
        }
        if ev.kind == EventKind::Heat {
            return self.process_heat_tick(ev, t);
        }
        if ev.kind == EventKind::Blast {
            ev.active.set(false);
            if let Some(idx) = self.blasts.iter().position(|b| b.ev.id == ev.id) {
                self.blasts.remove(idx);
            }
            let p = self.player_stats(t);
            let st = self.target_state(t, &p);
            let mut pkt = Packet::default();
            let out = self.output_mult(t, &p, 1.0);
            self.add_raw_to(&mut pkt, ev.raw, "Blast", false, true, &st, t, out);
            return self.apply_packet(
                pkt,
                t,
                ApplyMeta {
                    weak: false,
                    source: Some("blast".to_string()),
                    ..ApplyMeta::new()
                },
            );
        }
        let ty = ev.type_.clone().unwrap_or_default();
        if let Some(g) = &ev.gas {
            if !g.borrow().active {
                return false;
            }
        }
        let p = self.player_stats(t);
        let st = self.target_state(t, &p);
        let ty2 = if ty == "__magElectric" {
            "Electricity"
        } else {
            ty.as_str()
        };
        let pkt = {
            let mut pkt = Packet::default();
            let d = sim::dot_info(ty2).unwrap_or_else(|| {
                sim::dot_info("Electricity").unwrap_or(sim::DotInfo {
                    k: 0.5,
                    delay: 0.0,
                    cap: f64::INFINITY,
                    armor: true,
                })
            });
            let out = self.output_mult(t, &p, 1.0);
            self.add_raw_to(&mut pkt, ev.raw, ty2, ty == "Slash", d.armor, &st, t, out);
            pkt
        };
        ev.active.set(false);
        let source = if ty == "__magElectric" {
            "magnetic"
        } else {
            "dot"
        };
        self.apply_packet(
            pkt,
            t,
            ApplyMeta {
                weak: false,
                source: Some(source.to_string()),
                ..ApplyMeta::new()
            },
        )
    }

    /* ---------- shots ---------- */
    fn schedule_next_shot(&mut self, t: f64) {
        let cfg = self.cfg;
        let d = &cfg.dyn_cfg;
        let periodic = cfg.mag.map(|m| m > 0.0).unwrap_or(false) && cfg.reload.is_some();
        let p = self.player_stats(t);
        if !periodic {
            self.next_shot = t + 1.0 / cfg.rate;
            return;
        }
        let mag_empty = !(self.ammo_left >= p.ammo_cost - EPS);
        if mag_empty {
            self.reload_start = t + 1.0 / cfg.rate;
            self.reload_end = self.reload_start + p.reload;
            self.reloading = true;
            self.next_shot = self.reload_end;
            if self.events.reloads.len() < 5000 {
                self.events.reloads.push(ReloadEvent {
                    start: self.reload_start,
                    end: self.reload_end,
                });
            }
            if let Some(tr) = self.trace.as_mut() {
                tr.reload(t, self.reload_start, self.reload_end);
            }
            if cfg.arc_plated.is_some() {
                if let Some(dp) = &d.arc_plated {
                    self.plated = Plated {
                        start: self.reload_end,
                        until: self.reload_end + dp.dur,
                        bonus: dp.full,
                    };
                }
            }
            self.ammo_left = d.mag_capacity.unwrap_or(0.0);
        } else {
            self.reloading = false;
            self.next_shot = t + 1.0 / cfg.rate;
        }
    }

    fn consume_ammo(&mut self, t: f64) {
        let cfg = self.cfg;
        let periodic = cfg.mag.map(|m| m > 0.0).unwrap_or(false) && cfg.reload.is_some();
        if !periodic {
            return;
        }
        let p = self.player_stats(t);
        self.ammo_left = (self.ammo_left - p.ammo_cost).max(0.0);
    }

    /// Galvanic Reload (Incarnon EVO3, Normal form): 40% chance to restore one round into the
    /// magazine from the ammo pool when the shot hits a target already affected by Electricity
    /// (once per shot regardless of pellets/multishot).
    fn galvanic_reload_shot(&mut self, _t: f64, elec_before: bool) {
        let cfg = self.cfg;
        if cfg.galvanic_reload <= 0.0 || !elec_before {
            return;
        }
        let periodic = cfg.mag.map(|m| m > 0.0).unwrap_or(false) && cfg.reload.is_some();
        if !periodic {
            return;
        }
        let roll = self.rand_next();
        if roll < cfg.galvanic_reload {
            let cap = cfg.dyn_cfg.mag_capacity.unwrap_or(0.0);
            self.ammo_left = (self.ammo_left + 1.0).min(cap);
        }
    }

    fn before_shot(&mut self, t: f64) {
        self.flare_this_shot = false;
        let cfg = self.cfg;
        if cfg.arc_flare.is_some() {
            let p = self.player_stats(t);
            let w_heat = cfg.w[sim::ti("Heat")];
            let p_eff = if cfg.tau_active {
                p.p * (1.0 + 0.1 * self.active_status("Tau", t).min(10.0))
            } else {
                p.p
            };
            let p_multi = p.multishot;
            let no_shot;
            if cfg.beam.is_some() {
                let no_for_k = |k: f64| -> f64 {
                    let q = k * p_eff;
                    let nf = (q + EPS).floor();
                    let fr = q - nf;
                    (1.0 - w_heat).powf(nf) * (1.0 - fr * w_heat)
                };
                let n_b = (p_multi + EPS).floor();
                let n_f = p_multi - n_b;
                no_shot = (1.0 - n_f) * no_for_k(n_b) + n_f * no_for_k(n_b + 1.0);
            } else {
                let p_pellet = 1.0 - {
                    let w = w_heat;
                    let nf = (p_eff + EPS).floor();
                    let fr = p_eff - nf;
                    (1.0 - w).powf(nf) * (1.0 - fr * w)
                };
                let n_b = (p_multi + EPS).floor();
                let n_f = p_multi - n_b;
                no_shot = (1.0 - p_pellet).powf(n_b) * (1.0 - n_f * p_pellet);
            }
            self.flare_shot_chance = if self.expected { 1.0 - no_shot } else { 0.0 };
        }
    }

    fn roll_crit_tier(&mut self, cc_raw: f64, _t: f64, no_vig: bool) -> f64 {
        let cfg = self.cfg;
        let c = cc_raw.max(0.0);
        let mut tier = c.floor()
            + if self.rand_next() < c - c.floor() {
                1.0
            } else {
                0.0
            };
        if tier > 0.0 && !no_vig && cfg.vig_p != 0.0 && self.rand_next() < cfg.vig_p {
            tier += 1.0;
        }
        tier
    }

    fn record_direct_damage(
        &mut self,
        _t: f64,
        pkt: &Packet,
        _weight: f64,
        _p: &PlayerStats,
        _st: &TargetState,
    ) {
        self.last_packet = Some(*pkt);
    }

    fn finish_shot(&mut self, _t: f64, killed: bool) -> bool {
        killed
    }

    fn resolve_stochastic_procs(
        &mut self,
        t: f64,
        pr: &PlayerStats,
        tier: f64,
        crit_mult: f64,
        _shot_out: f64,
    ) -> f64 {
        let cfg = self.cfg;
        let p_eff = if cfg.tau_active {
            pr.p * (1.0 + 0.1 * self.active_status("Tau", t).min(10.0))
        } else {
            pr.p
        };
        let nf = (p_eff + EPS).floor();
        let fr = p_eff - nf;
        let n_proc = nf + if self.rand_next() < fr { 1.0 } else { 0.0 };
        let types: Vec<&str> = TYPES
            .iter()
            .copied()
            .filter(|k| cfg.w[sim::ti(k)] > 0.0)
            .collect();
        let mut cum = Vec::with_capacity(types.len());
        let mut acc = 0.0;
        for k in &types {
            acc += cfg.w[sim::ti(k)];
            cum.push(acc);
        }
        let mut enc = 0.0;
        let mut proc_dead = false;
        let mut forced_types: Vec<String> = Vec::new();
        let mut pi = 0.0;
        while pi < n_proc && !types.is_empty() && !proc_dead {
            let u = self.rand_next();
            let mut k2 = 0usize;
            while k2 + 1 < cum.len() && u > cum[k2] {
                k2 += 1;
            }
            let ty = types[k2];
            enc += 1.0;
            if self.apply_proc(ty, 1.0, t, crit_mult, pr, ProcMeta::default()) {
                proc_dead = true;
            }
            if let Some(cv) = &cfg.conv {
                if ty == cv.from
                    && self.rand_next() < cfg.conv_chance
                    && !forced_types.contains(&cv.to)
                {
                    forced_types.push(cv.to.clone());
                }
            }
            pi += 1.0;
        }
        if !proc_dead {
            for fp in &cfg.forced {
                if fp.on_crit && tier >= 1.0 && self.rand_next() < fp.chance {
                    if !forced_types.contains(&fp.proc_type) {
                        forced_types.push(fp.proc_type.clone());
                    }
                }
            }
            let keys = forced_types.clone();
            for ft in keys {
                enc += 1.0;
                if self.apply_proc(&ft, 1.0, t, crit_mult, pr, ProcMeta::default()) {
                    proc_dead = true;
                    break;
                }
            }
        }
        if !proc_dead {
            if let Some(ar) = &cfg.arc_random {
                if ar.chance > 0.0 && self.rand_next() < ar.chance {
                    let mut ri = 0.0;
                    while ri < ar.statuses {
                        enc += 1.0;
                        let idx = (self.rand_next() * RANDOM_STATUS_LEN as f64).floor() as usize;
                        let rty = RANDOM_STATUS[idx.min(RANDOM_STATUS_LEN - 1)];
                        if self.apply_proc(rty, 1.0, t, crit_mult, pr, ProcMeta::default()) {
                            break;
                        }
                        ri += 1.0;
                    }
                }
            }
        }
        enc
    }

    fn process_shot(&mut self, t: f64) -> bool {
        let cfg = self.cfg;
        if cfg.beam.is_some() {
            return self.process_beam_shot(t);
        }
        let p = self.player_stats(t);
        let mut weights: Vec<f64> = Vec::new();
        let mut pellets: i64;
        if cfg.melee {
            weights.push(1.0);
            pellets = 1;
            let _ = pellets;
        } else if self.expected {
            let full = (p.multishot + EPS).floor();
            let frac = (p.multishot - full).max(0.0);
            let mut i = 0.0;
            while i < full {
                weights.push(1.0);
                i += 1.0;
            }
            if frac > EPS {
                weights.push(frac);
            }
            pellets = weights.len() as i64;
        } else {
            let full = (p.multishot + EPS).floor();
            let frac = p.multishot - full;
            pellets = full as i64 + if self.rand_next() < frac { 1 } else { 0 };
            for _ in 0..pellets.max(0) {
                weights.push(1.0);
            }
        }
        let wr = cfg.weak_rate;
        let mut shot_crit_first = 1.0;
        let mut shot_out = 1.0;
        if let Some(ns) = &cfg.arc_next_shot {
            shot_out = if self.expected {
                1.0 + ns.bonus * self.prev_weak_prob
            } else {
                1.0 + ns.bonus * if self.prev_weak { 1.0 } else { 0.0 }
            };
        }
        let mut enc_shot_procs = 0.0;
        let mut any_weak_this_shot = false;
        let mut shot_en_big = false;
        let mut shot_en_hit = false;
        let mut chip_heads_hits = 0.0;
        let mut chip_tails_hits = 0.0;

        for wi in 0..weights.len() {
            let weight = weights[wi];
            let mut is_wp = false;
            if self.expected {
                is_wp = false;
            } else {
                is_wp = wr > 0.0 && self.rand_next() < wr;
            }
            if is_wp {
                any_weak_this_shot = true;
            }
            let p0 = self.player_stats(t);
            let st0 = self.target_state(t, &p0);
            let mut target_died;
            if self.expected {
                let weak_share = if wr > 0.0 && st0.crit_direct > EPS {
                    (wr * cfg.wp_mult * st0.cc_wp_eff.mult) / st0.crit_direct
                } else {
                    0.0
                };
                let pkt = self.direct_packet(
                    &p0,
                    t,
                    &st0,
                    DirectOpts {
                        weight: Some(weight),
                        crit_mult: Some(st0.crit_direct),
                        shot_out: Some(shot_out),
                        ..Default::default()
                    },
                );
                self.record_direct_damage(t, &pkt, weight, &p0, &st0);
                target_died = self.apply_packet(
                    pkt,
                    t,
                    ApplyMeta {
                        weak: false,
                        gated: true,
                        gate_bypass: Some(weak_share),
                        source: Some("direct".to_string()),
                        ..ApplyMeta::new()
                    },
                );
                if target_died {
                    if !self.respawn {
                        return self.finish_shot(t, true);
                    }
                    if cfg.arc_crux.is_some() && wr > 0.0 {
                        self.add_shared("crux", weight * wr, t);
                    }
                    continue;
                }
                // NOTE: webapp `combat.ts` reads `cfg.arcDuplicateChance` at the root config, but
                // `configure()` stores it under `cfg.dyn`, so those Melee Duplicate branches are
                // unreachable in the reference engine. Kept faithful by not activating them.
                if cfg.arc_crux.is_some() && wr > 0.0 {
                    self.add_shared("crux", weight * wr, t);
                }
                let p_eff = if cfg.tau_active {
                    p0.p * (1.0 + 0.1 * self.active_status("Tau", t).min(10.0))
                } else {
                    p0.p
                };
                let tau_eff = p_eff;
                let mut procs: HashMap<String, f64> = HashMap::new();
                let mut proc_crit_sum: HashMap<String, f64> = HashMap::new();
                fn add_p(
                    procs: &mut HashMap<String, f64>,
                    pcs: &mut HashMap<String, f64>,
                    k: &str,
                    v: f64,
                    crit_mult: f64,
                ) {
                    if !(v > EPS) {
                        return;
                    }
                    *procs.entry(k.to_string()).or_insert(0.0) += v;
                    *pcs.entry(k.to_string()).or_insert(0.0) += v * crit_mult;
                }
                for k in TYPES {
                    add_p(
                        &mut procs,
                        &mut proc_crit_sum,
                        k,
                        weight * tau_eff * cfg.w[sim::ti(k)],
                        st0.crit_e,
                    );
                }
                let p_crit = (1.0 - wr)
                    * sim::hit_crit_prob(st0.cc_body_raw, cfg.arc_crit.as_ref())
                    + wr * sim::hit_crit_prob(st0.cc_wp_raw, cfg.arc_crit.as_ref());
                let crit_e = st0.crit_e;
                let m_cond = if p_crit > EPS {
                    1.0 + (crit_e - 1.0) / p_crit
                } else {
                    1.0
                };
                let mut fc_types: Vec<String> = Vec::new();
                for fp in &cfg.forced {
                    if fp.on_crit && !fc_types.contains(&fp.proc_type) {
                        fc_types.push(fp.proc_type.clone());
                    }
                }
                let mut conv_to: Option<String> = None;
                let mut conv_b = 0.0;
                if let Some(cv) = &cfg.conv {
                    if !cv.from.is_empty() && !cv.to.is_empty() && cfg.conv_chance > 0.0 {
                        let mu = tau_eff * cfg.w[sim::ti(&cv.from)];
                        if mu > 0.0 {
                            let nf = mu.floor();
                            let fr = mu - nf;
                            let p_conv = 1.0
                                - (1.0 - cfg.conv_chance).powf(nf) * (1.0 - fr * cfg.conv_chance);
                            if p_conv > EPS {
                                conv_to = Some(cv.to.clone());
                                conv_b = p_conv;
                                if !fc_types.contains(&cv.to) {
                                    fc_types.push(cv.to.clone());
                                }
                            }
                        }
                    }
                }
                for k in fc_types {
                    let mut keep = 1.0;
                    for fp in &cfg.forced {
                        if fp.on_crit && fp.proc_type == k {
                            keep *= 1.0 - sim::clamp(p_crit * fp.chance, 0.0, 1.0);
                        }
                    }
                    let a = 1.0 - keep;
                    let b = if conv_to.as_deref() == Some(k.as_str()) {
                        conv_b
                    } else {
                        0.0
                    };
                    let total = a + b - a * b;
                    if !(total > EPS) {
                        continue;
                    }
                    let part_crit = a + p_crit * b - a * b;
                    let part_non = (1.0 - p_crit) * b;
                    let avg_crit = (part_crit * m_cond + part_non) / total;
                    add_p(&mut procs, &mut proc_crit_sum, &k, weight * total, avg_crit);
                }
                if let Some(ar) = &cfg.arc_random {
                    if ar.chance > 0.0 {
                        let each = weight * ar.chance * ar.statuses / RANDOM_STATUS_LEN as f64;
                        for k in RANDOM_STATUS {
                            add_p(&mut procs, &mut proc_crit_sum, k, each, crit_e);
                        }
                    }
                }
                for k in TYPES {
                    let amt = procs.get(k).copied().unwrap_or(0.0);
                    if !(amt > EPS) {
                        continue;
                    }
                    let crit_use = proc_crit_sum.get(k).copied().unwrap_or(0.0) / amt;
                    let px = self.player_stats(t);
                    if self.apply_proc(k, amt, t, crit_use, &px, ProcMeta::default()) {
                        if !self.respawn {
                            return self.finish_shot(t, true);
                        }
                        break;
                    }
                }
                if wi == 0 {
                    shot_crit_first = st0.crit_e;
                }
                enc_shot_procs += procs.values().sum::<f64>();
            } else {
                // ---- stochastic pellet ----
                shot_en_hit = true;
                let pr = p0;
                let st = self.target_state(t, &pr);
                let c_body = st.cc_body_raw;
                let c_wp = st.cc_wp_raw;
                let cc_raw = if is_wp { c_wp } else { c_body };
                let tier = self.roll_crit_tier(cc_raw, t, false);
                let cm_eff = st.cm - 1.0 + st.cold_bonus;
                let crit_mult_actual = 1.0 + tier * cm_eff;
                let crit_for_dot = crit_mult_actual;
                if wi == 0 {
                    shot_crit_first = crit_for_dot;
                }
                if tier >= 1.0 {
                    self.crit_hits += 1.0;
                }
                self.hit_count += 1.0;
                if tier >= 2.0 {
                    shot_en_big = true;
                }
                let pkt = self.direct_packet(
                    &pr,
                    t,
                    &st,
                    DirectOpts {
                        crit_mult: Some(crit_mult_actual),
                        is_wp,
                        wp: Some(cfg.wp_mult),
                        shot_out: Some(shot_out),
                        ..Default::default()
                    },
                );
                self.record_direct_damage(t, &pkt, 1.0, &pr, &st);
                target_died = self.apply_packet(
                    pkt,
                    t,
                    ApplyMeta {
                        weak: is_wp,
                        gated: true,
                        source: Some("direct".to_string()),
                        ..ApplyMeta::new()
                    },
                );
                if target_died {
                    if !self.respawn || self.expected {
                        return self.finish_shot(t, true);
                    }
                    if cfg.arc_crux.is_some() && is_wp {
                        self.add_shared("crux", 1.0, t);
                    }
                    if is_wp {
                        chip_heads_hits += 1.0;
                    } else {
                        chip_tails_hits += 1.0;
                    }
                    continue;
                }
                if cfg.arc_crux.is_some() && is_wp {
                    self.add_shared("crux", 1.0, t);
                }
                // Melee Duplicate branch unreachable in webapp (see note above).
                let p_eff = if cfg.tau_active {
                    pr.p * (1.0 + 0.1 * self.active_status("Tau", t).min(10.0))
                } else {
                    pr.p
                };
                let nf = (p_eff + EPS).floor();
                let fr = p_eff - nf;
                let n_proc = nf + if self.rand_next() < fr { 1.0 } else { 0.0 };
                let types: Vec<&str> = TYPES
                    .iter()
                    .copied()
                    .filter(|k| cfg.w[sim::ti(k)] > 0.0)
                    .collect();
                let mut cum = Vec::with_capacity(types.len());
                let mut acc = 0.0;
                for k in &types {
                    acc += cfg.w[sim::ti(k)];
                    cum.push(acc);
                }
                let mut forced_types: Vec<String> = Vec::new();
                let mut proc_dead = false;
                let mut pi = 0.0;
                while pi < n_proc && !types.is_empty() && !proc_dead {
                    let u = self.rand_next();
                    let mut k2 = 0usize;
                    while k2 + 1 < cum.len() && u > cum[k2] {
                        k2 += 1;
                    }
                    let ty = types[k2];
                    enc_shot_procs += 1.0;
                    if self.apply_proc(ty, 1.0, t, crit_for_dot, &pr, ProcMeta::default()) {
                        proc_dead = true;
                    }
                    if let Some(cv) = &cfg.conv {
                        if ty == cv.from
                            && self.rand_next() < cfg.conv_chance
                            && !forced_types.contains(&cv.to)
                        {
                            forced_types.push(cv.to.clone());
                        }
                    }
                    pi += 1.0;
                }
                if !proc_dead {
                    for fp in &cfg.forced {
                        if fp.on_crit && tier >= 1.0 && self.rand_next() < fp.chance {
                            if !forced_types.contains(&fp.proc_type) {
                                forced_types.push(fp.proc_type.clone());
                            }
                        }
                    }
                    let keys = forced_types.clone();
                    for ft in keys {
                        enc_shot_procs += 1.0;
                        if self.apply_proc(&ft, 1.0, t, crit_for_dot, &pr, ProcMeta::default()) {
                            proc_dead = true;
                            break;
                        }
                    }
                }
                if !proc_dead {
                    if let Some(ar) = &cfg.arc_random {
                        if ar.chance > 0.0 && self.rand_next() < ar.chance {
                            let mut ri = 0.0;
                            while ri < ar.statuses {
                                let idx =
                                    (self.rand_next() * RANDOM_STATUS_LEN as f64).floor() as usize;
                                let rty = RANDOM_STATUS[idx.min(RANDOM_STATUS_LEN - 1)];
                                enc_shot_procs += 1.0;
                                if self.apply_proc(
                                    rty,
                                    1.0,
                                    t,
                                    crit_for_dot,
                                    &pr,
                                    ProcMeta::default(),
                                ) {
                                    break;
                                }
                                ri += 1.0;
                            }
                        }
                    }
                }
                if proc_dead {
                    if !self.respawn || self.expected {
                        return self.finish_shot(t, true);
                    }
                }
                shot_en_hit = true;
                if is_wp {
                    chip_heads_hits += 1.0;
                } else {
                    chip_tails_hits += 1.0;
                }
            }
        }
        // After all pellets: Chipflip buffs / history
        if let Some(chip) = &cfg.arc_chip {
            let chip_pellets = chip.pellets;
            let chip_dur = chip.dur;
            if !self.expected {
                if chip_heads_hits >= chip_pellets {
                    self.chip_heads_until = t + chip_dur;
                }
                if chip_tails_hits >= chip_pellets {
                    self.chip_tails_until = t + chip_dur;
                }
            } else {
                let p_shot = self.player_stats(t);
                let n_base = (p_shot.multishot + EPS).floor();
                let n_frac = p_shot.multishot - n_base;
                let binom = |n: f64, k: f64| -> f64 {
                    let mut v = 1.0;
                    let mut i = 1.0;
                    while i <= k {
                        v = v * (n - k + i) / i;
                        i += 1.0;
                    }
                    v
                };
                let ge3 = |n: f64, p0: f64| -> f64 {
                    let mut s = 0.0;
                    let mut x = 3.0;
                    while x <= n {
                        s += binom(n, x) * p0.powf(x) * (1.0 - p0).powf(n - x);
                        x += 1.0;
                    }
                    s
                };
                let trig = |p0: f64| -> f64 {
                    (1.0 - n_frac) * ge3(n_base, p0) + n_frac * ge3(n_base + 1.0, p0)
                };
                let p_h = trig(wr);
                let p_t = trig(1.0 - wr);
                self.chip_history.push(ChipShot { t, p_h, p_t });
                if self.chip_history.len() > 64 {
                    self.chip_history.remove(0);
                }
            }
        }
        // Secondary Encumber
        if let Some(enc) = &cfg.arc_encumber {
            if enc.chance > 0.0 {
                if self.expected {
                    let p_shot0 = self.player_stats(t);
                    let p_eff0 = if cfg.tau_active {
                        p_shot0.p * (1.0 + 0.1 * self.active_status("Tau", t).min(10.0))
                    } else {
                        p_shot0.p
                    };
                    let chance = sim::encumber_per_shot(p_eff0, p_shot0.multishot, enc.chance);
                    if chance > 0.0 {
                        let each = chance / RANDOM_STATUS_LEN as f64;
                        for k in RANDOM_STATUS {
                            let px = self.player_stats(t);
                            if self.apply_proc(
                                k,
                                each,
                                t,
                                shot_crit_first,
                                &px,
                                ProcMeta::default(),
                            ) {
                                if !self.respawn {
                                    return self.finish_shot(t, true);
                                }
                                break;
                            }
                        }
                    }
                } else if enc_shot_procs > 0.0 {
                    let chance = 1.0 - (1.0 - enc.chance).powf(enc_shot_procs);
                    if self.rand_next() < chance {
                        let idx = (self.rand_next() * RANDOM_STATUS_LEN as f64).floor() as usize;
                        let rty = RANDOM_STATUS[idx.min(RANDOM_STATUS_LEN - 1)];
                        let px = self.player_stats(t);
                        if self.apply_proc(rty, 1.0, t, shot_crit_first, &px, ProcMeta::default()) {
                            if !self.respawn {
                                return self.finish_shot(t, true);
                            }
                        }
                    }
                }
            }
        }
        // Secondary Enervate: one activation per shot, 30/s cap
        if cfg.arc_crit.is_some() && !self.expected {
            if shot_en_hit && t - self.enervate.last_inc >= 1.0 / 30.0 - EPS {
                self.enervate.last_inc = t;
                self.enervate.n += 1.0;
                if shot_en_big {
                    self.enervate.big += 1.0;
                    let reset = cfg.arc_crit.as_ref().map(|c| c.reset).unwrap_or(1) as f64;
                    if self.enervate.big >= reset {
                        self.enervate.n = 0.0;
                        self.enervate.big = 0.0;
                    }
                }
            }
        }
        // Update Longbow Sharpshot previous-shot weak flag/probability
        if cfg.arc_next_shot.is_some() {
            let any_w = if self.expected {
                if wr > 0.0 {
                    1.0 - (1.0 - wr).powf(p.multishot)
                } else {
                    0.0
                }
            } else if any_weak_this_shot {
                1.0
            } else {
                0.0
            };
            self.prev_weak_prob = any_w;
            self.prev_weak = any_weak_this_shot;
        }
        self.shots_fired += 1.0;
        if let Some(tr) = self.trace.as_mut() {
            tr.shot(t);
        }
        false
    }

    fn process_beam_shot(&mut self, t: f64) -> bool {
        let cfg = self.cfg;
        let wr = cfg.weak_rate;
        let p0 = self.player_stats(t);
        let st0 = self.target_state(t, &p0);
        if !(p0.multishot > 0.0) {
            return false;
        }
        let ramp = self.take_beam_ramp(t);
        let p_multi = p0.multishot;
        let mut shot_out = 1.0;
        if let Some(ns) = &cfg.arc_next_shot {
            shot_out = if self.expected {
                1.0 + ns.bonus * self.prev_weak_prob
            } else {
                1.0 + ns.bonus * if self.prev_weak { 1.0 } else { 0.0 }
            };
        }
        let mut direct_dead = false;
        let mut proc_dead = false;
        let mut chip_heads_hits = 0.0;
        let mut chip_tails_hits = 0.0;
        let mut shot_en_hit = false;
        let mut shot_en_big = false;
        let mut any_weak_this_shot = false;
        let mut enc_shot_procs = 0.0;
        if self.expected {
            let crit_direct = st0.crit_direct;
            let weak_share = if wr > 0.0 && crit_direct > EPS {
                (wr * cfg.wp_mult * st0.cc_wp_eff.mult) / crit_direct
            } else {
                0.0
            };
            let pkt = self.direct_packet(
                &p0,
                t,
                &st0,
                DirectOpts {
                    weight: Some(p_multi * ramp),
                    crit_mult: Some(crit_direct),
                    shot_out: Some(shot_out),
                    ..Default::default()
                },
            );
            self.record_direct_damage(t, &pkt, p_multi * ramp, &p0, &st0);
            direct_dead = self.apply_packet(
                pkt,
                t,
                ApplyMeta {
                    weak: false,
                    gated: true,
                    gate_bypass: Some(weak_share),
                    source: Some("direct".to_string()),
                    ..ApplyMeta::new()
                },
            );
            if direct_dead && !self.respawn {
                return self.finish_shot(t, true);
            }
            if !direct_dead && cfg.microwave {
                self.microwave = true;
            }
            if !direct_dead {
                let proc_scale = p_multi * ramp;
                let p_eff = if cfg.tau_active {
                    p0.p * (1.0 + 0.1 * self.active_status("Tau", t).min(10.0))
                } else {
                    p0.p
                };
                for k in TYPES {
                    let amt = p_multi * p_eff * cfg.w[sim::ti(k)];
                    if !(amt > EPS) {
                        continue;
                    }
                    let px = self.player_stats(t);
                    let stx = self.target_state(t, &px);
                    if self.apply_proc(
                        k,
                        amt,
                        t,
                        stx.crit_e,
                        &px,
                        ProcMeta {
                            no_arcane: false,
                            proc_scale,
                        },
                    ) {
                        if !self.respawn {
                            return self.finish_shot(t, true);
                        }
                        proc_dead = true;
                        break;
                    }
                }
                if !proc_dead {
                    let p_crit = (1.0 - wr)
                        * sim::hit_crit_prob(st0.cc_body_raw, cfg.arc_crit.as_ref())
                        + wr * sim::hit_crit_prob(st0.cc_wp_raw, cfg.arc_crit.as_ref());
                    let crit_e = st0.crit_e;
                    let m_cond = if p_crit > EPS {
                        1.0 + (crit_e - 1.0) / p_crit
                    } else {
                        1.0
                    };
                    let mut fc_types: Vec<String> = Vec::new();
                    for fp in &cfg.forced {
                        if fp.on_crit && !fc_types.contains(&fp.proc_type) {
                            fc_types.push(fp.proc_type.clone());
                        }
                    }
                    let mut conv_to: Option<String> = None;
                    let mut conv_b = 0.0;
                    if let Some(cv) = &cfg.conv {
                        if !cv.from.is_empty() && !cv.to.is_empty() && cfg.conv_chance > 0.0 {
                            let mu_conv = p_multi * p_eff * cfg.w[sim::ti(&cv.from)];
                            if mu_conv > 0.0 {
                                let nf = mu_conv.floor();
                                let fr = mu_conv - nf;
                                let p_conv = 1.0
                                    - (1.0 - cfg.conv_chance).powf(nf)
                                        * (1.0 - fr * cfg.conv_chance);
                                if p_conv > EPS {
                                    conv_to = Some(cv.to.clone());
                                    conv_b = p_conv;
                                    if !fc_types.contains(&cv.to) {
                                        fc_types.push(cv.to.clone());
                                    }
                                }
                            }
                        }
                    }
                    for k in fc_types {
                        let mut keep = 1.0;
                        for fp in &cfg.forced {
                            if fp.on_crit && fp.proc_type == k {
                                keep *= 1.0 - sim::clamp(p_crit * fp.chance, 0.0, 1.0);
                            }
                        }
                        let a = 1.0 - keep;
                        let b = if conv_to.as_deref() == Some(k.as_str()) {
                            conv_b
                        } else {
                            0.0
                        };
                        let total = a + b - a * b;
                        if !(total > EPS) {
                            continue;
                        }
                        let part_crit = a + p_crit * b - a * b;
                        let part_non = (1.0 - p_crit) * b;
                        let avg_crit = (part_crit * m_cond + part_non) / total;
                        let px = self.player_stats(t);
                        if self.apply_proc(
                            &k,
                            total,
                            t,
                            avg_crit,
                            &px,
                            ProcMeta {
                                no_arcane: false,
                                proc_scale,
                            },
                        ) {
                            if !self.respawn {
                                return self.finish_shot(t, true);
                            }
                            proc_dead = true;
                            break;
                        }
                    }
                }
                if !proc_dead && cfg.arc_crux.is_some() && wr > 0.0 {
                    self.add_shared("crux", wr, t);
                }
                if !proc_dead {
                    if let Some(enc) = &cfg.arc_encumber {
                        if enc.chance > 0.0 {
                            let chance = sim::encumber_per_shot(p_multi * p_eff, 1.0, enc.chance);
                            if chance > 0.0 {
                                let each = chance / RANDOM_STATUS_LEN as f64;
                                for k in RANDOM_STATUS {
                                    let px = self.player_stats(t);
                                    if self.apply_proc(
                                        k,
                                        each,
                                        t,
                                        st0.crit_e,
                                        &px,
                                        ProcMeta {
                                            no_arcane: false,
                                            proc_scale,
                                        },
                                    ) {
                                        if !self.respawn {
                                            return self.finish_shot(t, true);
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        } else {
            let k_base = (p_multi + EPS).floor();
            let k_frac = p_multi - k_base;
            let k_mul = k_base + if self.rand_next() < k_frac { 1.0 } else { 0.0 };
            let is_wp = wr > 0.0 && self.rand_next() < wr;
            if is_wp {
                any_weak_this_shot = true;
            }
            shot_en_hit = true;
            let cc_raw = if is_wp {
                st0.cc_wp_raw
            } else {
                st0.cc_body_raw
            };
            let tier = self.roll_crit_tier(cc_raw, t, false);
            let cm_eff = st0.cm - 1.0 + st0.cold_bonus;
            let crit_mult = 1.0 + tier * cm_eff;
            if tier >= 1.0 {
                self.crit_hits += 1.0;
            }
            self.hit_count += 1.0;
            if tier >= 2.0 {
                shot_en_big = true;
            }
            let proc_scale = k_mul * ramp;
            let pkt = self.direct_packet(
                &p0,
                t,
                &st0,
                DirectOpts {
                    weight: Some(k_mul * ramp),
                    crit_mult: Some(crit_mult),
                    is_wp,
                    wp: Some(cfg.wp_mult),
                    shot_out: Some(shot_out),
                    ..Default::default()
                },
            );
            self.record_direct_damage(t, &pkt, k_mul * ramp, &p0, &st0);
            direct_dead = self.apply_packet(
                pkt,
                t,
                ApplyMeta {
                    weak: is_wp,
                    gated: true,
                    source: Some("direct".to_string()),
                    ..ApplyMeta::new()
                },
            );
            if direct_dead {
                if !self.respawn {
                    return self.finish_shot(t, true);
                }
            } else {
                if cfg.microwave {
                    self.microwave = true;
                }
                if cfg.arc_crux.is_some() && is_wp {
                    self.add_shared("crux", 1.0, t);
                }
                let p_eff = if cfg.tau_active {
                    p0.p * (1.0 + 0.1 * self.active_status("Tau", t).min(10.0))
                } else {
                    p0.p
                };
                let n_proc_chance = k_mul * p_eff;
                let base = (n_proc_chance + EPS).floor();
                let n_proc = base
                    + if self.rand_next() < n_proc_chance - base {
                        1.0
                    } else {
                        0.0
                    };
                let types: Vec<&str> = TYPES
                    .iter()
                    .copied()
                    .filter(|k| cfg.w[sim::ti(k)] > 0.0)
                    .collect();
                let mut cum = Vec::with_capacity(types.len());
                let mut acc = 0.0;
                for k in &types {
                    acc += cfg.w[sim::ti(k)];
                    cum.push(acc);
                }
                let mut forced_types: Vec<String> = Vec::new();
                let mut pi = 0.0;
                while pi < n_proc && !types.is_empty() && !proc_dead {
                    let u = self.rand_next();
                    let mut k2 = 0usize;
                    while k2 + 1 < cum.len() && u > cum[k2] {
                        k2 += 1;
                    }
                    let ty = types[k2];
                    enc_shot_procs += 1.0;
                    if self.apply_proc(
                        ty,
                        1.0,
                        t,
                        crit_mult,
                        &p0,
                        ProcMeta {
                            no_arcane: false,
                            proc_scale,
                        },
                    ) {
                        proc_dead = true;
                    }
                    if let Some(cv) = &cfg.conv {
                        if ty == cv.from
                            && self.rand_next() < cfg.conv_chance
                            && !forced_types.contains(&cv.to)
                        {
                            forced_types.push(cv.to.clone());
                        }
                    }
                    pi += 1.0;
                }
                if !proc_dead {
                    for fp in &cfg.forced {
                        if fp.on_crit && tier >= 1.0 && self.rand_next() < fp.chance {
                            if !forced_types.contains(&fp.proc_type) {
                                forced_types.push(fp.proc_type.clone());
                            }
                        }
                    }
                    let keys = forced_types.clone();
                    for ft in keys {
                        enc_shot_procs += 1.0;
                        if self.apply_proc(
                            &ft,
                            1.0,
                            t,
                            crit_mult,
                            &p0,
                            ProcMeta {
                                no_arcane: false,
                                proc_scale,
                            },
                        ) {
                            proc_dead = true;
                            break;
                        }
                    }
                }
                if proc_dead {
                    if !self.respawn {
                        return self.finish_shot(t, true);
                    }
                } else if let Some(ar) = &cfg.arc_random {
                    if ar.chance > 0.0 && self.rand_next() < ar.chance {
                        let mut ri = 0.0;
                        while ri < ar.statuses {
                            let idx =
                                (self.rand_next() * RANDOM_STATUS_LEN as f64).floor() as usize;
                            let rty = RANDOM_STATUS[idx.min(RANDOM_STATUS_LEN - 1)];
                            enc_shot_procs += 1.0;
                            if self.apply_proc(
                                rty,
                                1.0,
                                t,
                                crit_mult,
                                &p0,
                                ProcMeta {
                                    no_arcane: false,
                                    proc_scale,
                                },
                            ) {
                                break;
                            }
                            ri += 1.0;
                        }
                    }
                }
                if is_wp {
                    chip_heads_hits += k_mul;
                } else {
                    chip_tails_hits += k_mul;
                }
                if let Some(enc) = &cfg.arc_encumber {
                    if enc.chance > 0.0 && enc_shot_procs > 0.0 {
                        let chance = 1.0 - (1.0 - enc.chance).powf(enc_shot_procs);
                        if self.rand_next() < chance {
                            let idx =
                                (self.rand_next() * RANDOM_STATUS_LEN as f64).floor() as usize;
                            let rty = RANDOM_STATUS[idx.min(RANDOM_STATUS_LEN - 1)];
                            let px = self.player_stats(t);
                            if self.apply_proc(
                                rty,
                                1.0,
                                t,
                                crit_mult,
                                &px,
                                ProcMeta {
                                    no_arcane: false,
                                    proc_scale,
                                },
                            ) {
                                if !self.respawn {
                                    return self.finish_shot(t, true);
                                }
                            }
                        }
                    }
                }
            }
            if direct_dead && is_wp {
                chip_heads_hits += k_mul;
            } else if direct_dead {
                chip_tails_hits += k_mul;
            }
        }
        // Chipflip buffs/history
        if let Some(chip) = &cfg.arc_chip {
            let chip_pellets = chip.pellets;
            let chip_dur = chip.dur;
            if !self.expected {
                if chip_heads_hits >= chip_pellets {
                    self.chip_heads_until = t + chip_dur;
                }
                if chip_tails_hits >= chip_pellets {
                    self.chip_tails_until = t + chip_dur;
                }
            } else {
                let p_shot = self.player_stats(t);
                let n_base = (p_shot.multishot + EPS).floor();
                let n_frac = p_shot.multishot - n_base;
                let binom = |n: f64, k: f64| -> f64 {
                    let mut v = 1.0;
                    let mut i = 1.0;
                    while i <= k {
                        v = v * (n - k + i) / i;
                        i += 1.0;
                    }
                    v
                };
                let ge3 = |n: f64, p0: f64| -> f64 {
                    let mut s = 0.0;
                    let mut x = 3.0;
                    while x <= n {
                        s += binom(n, x) * p0.powf(x) * (1.0 - p0).powf(n - x);
                        x += 1.0;
                    }
                    s
                };
                let trig = |p0: f64| -> f64 {
                    (1.0 - n_frac) * ge3(n_base, p0) + n_frac * ge3(n_base + 1.0, p0)
                };
                let p_h = trig(wr);
                let p_t = trig(1.0 - wr);
                self.chip_history.push(ChipShot { t, p_h, p_t });
                if self.chip_history.len() > 64 {
                    self.chip_history.remove(0);
                }
            }
        }
        // Enervate stochastic: one activation per tick, 30/s cap
        if cfg.arc_crit.is_some() && !self.expected && shot_en_hit {
            if t - self.enervate.last_inc >= 1.0 / 30.0 - EPS {
                self.enervate.last_inc = t;
                self.enervate.n += 1.0;
                if shot_en_big {
                    self.enervate.big += 1.0;
                    let reset = cfg.arc_crit.as_ref().map(|c| c.reset).unwrap_or(1) as f64;
                    if self.enervate.big >= reset {
                        self.enervate.n = 0.0;
                        self.enervate.big = 0.0;
                    }
                }
            }
        }
        if cfg.arc_next_shot.is_some() {
            let any_w = if self.expected {
                wr
            } else if any_weak_this_shot {
                1.0
            } else {
                0.0
            };
            self.prev_weak_prob = any_w;
            self.prev_weak = any_weak_this_shot;
        }
        self.shots_fired += 1.0;
        if let Some(tr) = self.trace.as_mut() {
            tr.shot(t);
        }
        false
    }

    /* ---------- run loop ---------- */
    fn run(&mut self) -> RunResult {
        let t_max = self.t_max;
        let mut guard = 0i64;
        self.observe_buff_stats(0.0);
        while guard < 2_000_000 {
            guard += 1;
            if let Some(ended) = self.ended_at {
                return RunResult {
                    killed: true,
                    ttk: Some(ended),
                    capped: false,
                };
            }
            if self.events.kills.len() as f64 >= self.max_kills {
                break;
            }
            let ev_t = self.heap.peek().map(|e| e.t).unwrap_or(f64::INFINITY);
            let shot_t = self.next_shot;
            let t = ev_t.min(shot_t).min(t_max + EPS);
            if t > t_max - EPS {
                break;
            }
            self.now = self.now.max(t);
            self.cleanup(t);
            if ev_t <= shot_t + EPS && ev_t <= t_max - EPS {
                let ev = match self.heap.pop() {
                    Some(e) => e,
                    None => continue,
                };
                if ev.kind == EventKind::Sample {
                    self.cleanup(t);
                    self.observe_buff_stats(t);
                    self.layer_snapshot(t);
                    let dt = self.trace.as_ref().map(|tr| tr.dt).unwrap_or(0.1);
                    let nx = ev.t + dt;
                    if nx < t_max - EPS {
                        let generation = -1;
                        let nev =
                            self.make_event(nx, EventKind::Sample, None, 0.0, generation, None);
                        self.heap.push(nev);
                    }
                    continue;
                }
                if !ev.active.get() || ev.generation != self.generation {
                    continue;
                }
                if ev.kind == EventKind::Heat {
                    let killed = self.process_heat_tick(&ev, t.max(ev.t));
                    if killed && !self.respawn {
                        return RunResult {
                            killed: true,
                            ttk: self.ended_at,
                            capped: false,
                        };
                    }
                } else {
                    let et = t.max(ev.t);
                    let killed = self.process_dot_event(&ev, et);
                    if killed && !self.respawn {
                        return RunResult {
                            killed: true,
                            ttk: self.ended_at,
                            capped: false,
                        };
                    }
                }
                self.cleanup(t);
                self.observe_buff_stats(t);
                self.layer_snapshot(t);
                continue;
            }
            if shot_t > t_max - EPS {
                break;
            }
            self.now = shot_t;
            self.cleanup(shot_t);
            self.before_shot(shot_t);
            let elec_before = self.active_status("Electricity", shot_t) > 0.0;
            self.process_shot(shot_t);
            if self.ended_at.is_some() {
                return RunResult {
                    killed: true,
                    ttk: self.ended_at,
                    capped: false,
                };
            }
            self.consume_ammo(shot_t);
            self.galvanic_reload_shot(shot_t, elec_before);
            self.schedule_next_shot(shot_t);
            self.cleanup(shot_t);
            self.observe_buff_stats(shot_t);
            self.layer_snapshot(shot_t);
            self.now = shot_t;
            if self.next_shot <= shot_t + EPS {
                break;
            }
        }
        RunResult {
            killed: !self.events.kills.is_empty(),
            ttk: None,
            capped: true,
        }
    }

    fn finish_capped(&self) -> DiscreteResult {
        let total = self.max_o + self.max_sh + self.max_h;
        let remaining = self.o + self.sh + self.h;
        let progress = if total > 0.0 {
            sim::clamp((total - remaining) / total, 1e-9, 1.0)
        } else {
            1.0
        };
        let est = self.t_max / progress;
        DiscreteResult {
            ttk: est,
            rate: 1.0 / est,
            progress,
            capped: true,
            t_overguard: self.t_o,
            t_shield: self.t_s,
            ..Default::default()
        }
    }
}

/* ---------------- exported adapters ---------------- */

fn env_num_or(env: &Value, key: &str, default: f64) -> f64 {
    let v = sim::get_num(env, key);
    if v != 0.0 && !v.is_nan() { v } else { default }
}

fn enemy_max_values(enemy: &Value) -> (f64, f64, f64) {
    (
        sim::get_num(enemy, "overguard"),
        sim::get_num(enemy, "shield"),
        sim::get_num(enemy, "health"),
    )
}

pub fn discrete_once(cfg: &Config, enemy: &Value, env: &Value) -> DiscreteResult {
    let t_max = env_num_or(env, "maxT", 600.0);
    let (o, sh, h) = enemy_max_values(enemy);
    let total = o + sh + h;
    if !(cfg.h > 0.0)
        || !(cfg.r > 0.0)
        || !(cfg.rate > 0.0)
        || !(cfg.p_pellets > 0.0)
        || total <= 0.0
    {
        return DiscreteResult {
            ttk: f64::INFINITY,
            rate: 0.0,
            progress: 0.0,
            ..Default::default()
        };
    }
    let s = Session::new(
        cfg,
        enemy,
        SessionOpts {
            expected: true,
            respawn: false,
            t_max,
            rand: None,
            trace: None,
            stack0: sim::get_num(env, "stack0"),
            shield_mech: env
                .get("shieldMech")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            max_kills: None,
            track_stats: false,
        },
    );
    let mut s = s;
    let r = s.run();
    if let Some(raw_ttk) = r.ttk {
        let ttk = raw_ttk.max(0.0);
        let rate = if ttk > 0.0 { 1.0 / ttk } else { 1e6 };
        return DiscreteResult {
            ttk,
            rate,
            progress: 1.0,
            capped: false,
            t_overguard: s.t_o,
            t_shield: s.t_s,
            ..Default::default()
        };
    }
    s.finish_capped()
}

pub fn discrete_sustained(cfg: &Config, enemy: &Value, env: &Value) -> DiscreteResult {
    let t_max = env_num_or(env, "maxT", 600.0);
    let max_kills = env_num_or(env, "maxKills", 40.0);
    let (o, sh, h) = enemy_max_values(enemy);
    let total = o + sh + h;
    if !(cfg.h > 0.0)
        || !(cfg.r > 0.0)
        || !(cfg.rate > 0.0)
        || !(cfg.p_pellets > 0.0)
        || total <= 0.0
    {
        return DiscreteResult {
            ttk: f64::INFINITY,
            rate: 0.0,
            progress: 0.0,
            kills: 0.0,
            first_ttk: None,
            capped: false,
            arc_start: 0.0,
            arc_avg: 0.0,
            ..Default::default()
        };
    }
    let mut s = Session::new(
        cfg,
        enemy,
        SessionOpts {
            expected: true,
            respawn: true,
            t_max,
            rand: None,
            trace: None,
            stack0: sim::get_num(env, "stack0"),
            shield_mech: env
                .get("shieldMech")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            max_kills: Some(max_kills),
            track_stats: false,
        },
    );
    s.run();
    let ks_len = s.events.kills.len();
    if ks_len == 0 {
        let c = s.finish_capped();
        return DiscreteResult {
            ttk: c.ttk,
            rate: c.rate,
            progress: c.progress,
            capped: c.capped,
            t_overguard: c.t_overguard,
            t_shield: c.t_shield,
            kills: 0.0,
            first_ttk: None,
            arc_start: 0.0,
            arc_avg: 0.0,
        };
    }
    let warm_default = if ks_len > 10 { 5i64 } else { 0i64 };
    let warm_req = match env.get("warmupKills") {
        None | Some(Value::Null) => warm_default,
        Some(v) => sim::vnum(v).max(0.0).floor() as i64,
    };
    let skip = warm_req.min(0.max(ks_len as i64 - 2)) as usize;
    let ks = &s.events.kills;
    let mut intervals: Vec<f64> = Vec::new();
    for i in skip..ks_len {
        intervals.push(if i == 0 {
            ks[0].t
        } else {
            ks[i].t - ks[i - 1].t
        });
    }
    let start_use = intervals.len().saturating_sub(20);
    let use_slice = &intervals[start_use..];
    let mut ttk = 0.0;
    for x in use_slice {
        ttk += *x;
    }
    ttk /= use_slice.len().max(1) as f64;
    let arc_dur = cfg
        .arc
        .as_ref()
        .map(|a| if a.dur != 0.0 { a.dur } else { 1.0 })
        .unwrap_or(1.0);
    let mut arc_start = 0.0;
    let mut arc_avg = 0.0;
    let mut n = 0usize;
    for i in (skip.max(1))..ks_len {
        let s0 = ks[i].arc_n;
        let iv = (ks[i].t - ks[i - 1].t).max(1e-9);
        arc_start += s0;
        n += 1;
        if s0 > 0.0 {
            let mut area = 0.0;
            let mut j = 0.0;
            while j < s0 {
                area += (s0 - j) * (iv - j * arc_dur).min(arc_dur).max(0.0);
                j += 1.0;
            }
            arc_avg += area / iv;
        }
    }
    if n > 0 {
        arc_start /= n as f64;
        arc_avg /= n as f64;
    }
    let rate = if ttk > 0.0 {
        1.0 / ttk
    } else if ttk == 0.0 {
        1e6
    } else {
        0.0
    };
    DiscreteResult {
        ttk,
        rate,
        progress: 1.0,
        capped: false,
        t_overguard: s.t_o,
        t_shield: s.t_s,
        kills: ks_len as f64,
        first_ttk: Some(ks[0].t),
        arc_start,
        arc_avg,
    }
}

fn pctl(arr: &[f64], q: f64) -> f64 {
    if arr.is_empty() {
        return 0.0;
    }
    let mut a = arr.to_vec();
    a.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    let idx = ((q * a.len() as f64).floor() as usize).min(a.len() - 1);
    a[idx]
}

/// Steady-state samples of `runs` independent `fightSim` runs, evaluated in parallel with Rayon.
/// Equivalent to `run_fight_sim(cfg, enemy, env, runs, seed).steady_samples` when `trace` is off
/// and per-run statistics are not needed (Monte Carlo races): the seed of run `k` is
/// `seed + k * 7919`, samples are returned in run order, and each run executes the exact same
/// `Session` loop.
pub fn steady_samples_parallel(
    cfg: &Config,
    enemy: &Value,
    env: &Value,
    runs: usize,
    seed: u32,
) -> Vec<f64> {
    use rayon::prelude::*;
    let t_max = env_num_or(env, "T", 60.0);
    let warmup = {
        let v = sim::get_num(env, "warmupKills");
        v.max(0.0).floor()
    };
    let shield_mech = env
        .get("shieldMech")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let per_run: Vec<Option<f64>> = (0..runs)
        .into_par_iter()
        .map(|run| {
            let seed_run = seed.wrapping_add((run as u32).wrapping_mul(7919));
            let rand = RandSource::Rng(Rng::new(seed_run));
            let mut s = Session::new(
                cfg,
                enemy,
                SessionOpts {
                    expected: false,
                    respawn: true,
                    t_max,
                    rand: Some(rand),
                    trace: None,
                    stack0: 0.0,
                    shield_mech,
                    max_kills: None,
                    track_stats: false,
                },
            );
            let _r = s.run();
            let kills = &s.events.kills;
            if kills.is_empty() {
                return None;
            }
            let w = (warmup).min(0.0_f64.max(kills.len() as f64 - 2.0)) as usize;
            let mut sum = 0.0;
            let mut n = 0usize;
            for i in w..kills.len() {
                sum += kills[i].t - if i == 0 { 0.0 } else { kills[i - 1].t };
                n += 1;
            }
            if n > 0 { Some(sum / n as f64) } else { None }
        })
        .collect();
    per_run.into_iter().flatten().collect()
}

pub fn run_fight_sim(
    cfg: &Config,
    enemy: &Value,
    env: &Value,
    runs: usize,
    seed: u32,
) -> FightSimResult {
    let t_max = env_num_or(env, "T", 60.0);
    let bins = t_max.ceil() as usize;
    let warmup = {
        let v = sim::get_num(env, "warmupKills");
        v.max(0.0).floor()
    };
    let mut steady_samples: Vec<f64> = Vec::new();
    let mut steady_per_run: Vec<Option<f64>> = Vec::new();
    let mut kills_at: Vec<Vec<f64>> = Vec::new();
    let mut total_kills: Vec<f64> = Vec::new();
    let mut ttks: Vec<f64> = Vec::new();
    let mut firsts: Vec<f64> = Vec::new();
    let mut trace_out: Option<Trace> = None;
    let mut proc_agg: HashMap<String, f64> = HashMap::new();
    let track_stats = env.get("trackStats") == Some(&Value::Bool(true))
        || (env.get("trackStats") != Some(&Value::Bool(false))
            && env.get("trace") != Some(&Value::Bool(false)));
    let mut buff_min: HashMap<String, f64> = HashMap::new();
    let mut buff_max: HashMap<String, f64> = HashMap::new();
    let mut total_shots = 0.0;
    let mut total_crit = 0.0;
    let mut total_hits = 0.0;
    let mut total_reload_time = 0.0;
    let mut total_direct = 0.0;
    let mut total_dot = 0.0;
    let mut total_arcane = 0.0;
    let mut total_magnetic = 0.0;
    let mut total_blast = 0.0;
    let shield_mech = env
        .get("shieldMech")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    use rayon::prelude::*;
    struct RunOut {
        cumulative: Vec<f64>,
        kills_len: f64,
        ttks: Vec<f64>,
        firsts: Vec<f64>,
        steady: Option<f64>,
        proc_totals: Vec<(String, f64)>,
        shots_fired: f64,
        crit_hits: f64,
        hit_count: f64,
        reload_events: Vec<(f64, f64)>,
        damage: [f64; 5],
        buffs: Vec<(&'static str, f64, f64)>,
        trace: Option<Trace>,
    }
    let trace_enabled = env.get("trace") != Some(&Value::Bool(false));
    // Each run is an independent `Session` with its own RNG seed (`seed + run * 7919`); evaluate
    // all runs in parallel and fold their outputs sequentially in run order, so the aggregate
    // values (and floating-point accumulation order) match the serial implementation.
    let run_one = |run: usize| -> RunOut {
        let seed_run = seed.wrapping_add((run as u32).wrapping_mul(7919));
        let rand = RandSource::Rng(Rng::new(seed_run));
        let make_trace = if run == 0 && trace_enabled {
            Some(Trace::new(t_max))
        } else {
            None
        };
        let mut s = Session::new(
            cfg,
            enemy,
            SessionOpts {
                expected: false,
                respawn: true,
                t_max,
                rand: Some(rand),
                trace: make_trace,
                stack0: 0.0,
                shield_mech,
                max_kills: None,
                track_stats,
            },
        );
        let _r = s.run();
        let kills: Vec<f64> = s.events.kills.iter().map(|k| k.t).collect();
        let mut cumulative = vec![0.0_f64; bins + 1];
        for kt in &kills {
            let start = kt.ceil() as i64;
            let end = bins as i64;
            let mut sec = start;
            while sec <= end {
                if sec >= 0 {
                    cumulative[sec as usize] += 1.0;
                }
                sec += 1;
            }
        }
        let mut ttks: Vec<f64> = Vec::new();
        let mut firsts: Vec<f64> = Vec::new();
        for i in 0..kills.len() {
            let prev = if i == 0 { 0.0 } else { kills[i - 1] };
            ttks.push(kills[i] - prev);
            if i == 0 {
                firsts.push(kills[i]);
            }
        }
        let mut steady: Option<f64> = None;
        if !kills.is_empty() {
            let w = (warmup).min(0.0_f64.max(kills.len() as f64 - 2.0)) as usize;
            let mut sum = 0.0;
            let mut n = 0usize;
            for i in w..kills.len() {
                sum += kills[i] - if i == 0 { 0.0 } else { kills[i - 1] };
                n += 1;
            }
            if n > 0 {
                steady = Some(sum / n as f64);
            }
        }
        let proc_totals: Vec<(String, f64)> =
            s.proc_totals.iter().map(|(k, v)| (k.clone(), *v)).collect();
        let mut buffs: Vec<(&'static str, f64, f64)> = Vec::new();
        if track_stats {
            for key in BUFF_KEYS {
                if let Some(e) = s.buff_ext.get(key) {
                    buffs.push((key, e.min, e.max));
                }
            }
        }
        let reload_events: Vec<(f64, f64)> =
            s.events.reloads.iter().map(|e| (e.start, e.end)).collect();
        let damage = [
            s.damage_totals.get("direct").copied().unwrap_or(0.0),
            s.damage_totals.get("dot").copied().unwrap_or(0.0),
            s.damage_totals.get("arcane").copied().unwrap_or(0.0),
            s.damage_totals.get("magnetic").copied().unwrap_or(0.0),
            s.damage_totals.get("blast").copied().unwrap_or(0.0),
        ];
        let mut trace = s.trace.take();
        if let Some(tr) = trace.as_mut() {
            tr.finalize();
        }
        RunOut {
            cumulative,
            kills_len: kills.len() as f64,
            ttks,
            firsts,
            steady,
            proc_totals,
            shots_fired: s.shots_fired,
            crit_hits: s.crit_hits,
            hit_count: s.hit_count,
            reload_events,
            damage,
            buffs,
            trace,
        }
    };
    let outs: Vec<RunOut> = (0..runs).into_par_iter().map(run_one).collect();
    for out in outs {
        kills_at.push(out.cumulative);
        total_kills.push(out.kills_len);
        ttks.extend(out.ttks);
        firsts.extend(out.firsts);
        if let Some(st) = out.steady {
            steady_samples.push(st);
        }
        steady_per_run.push(out.steady);
        for (k, v) in &out.proc_totals {
            *proc_agg.entry(k.clone()).or_insert(0.0) += *v;
        }
        total_shots += out.shots_fired;
        total_crit += out.crit_hits;
        total_hits += out.hit_count;
        for (start, end) in &out.reload_events {
            total_reload_time += t_max.min(*end) - t_max.min(*start);
        }
        total_direct += out.damage[0];
        total_dot += out.damage[1];
        total_arcane += out.damage[2];
        total_magnetic += out.damage[3];
        total_blast += out.damage[4];
        for (key, mn, mx) in out.buffs {
            if let Some(cur) = buff_min.get_mut(key) {
                if mn < *cur {
                    *cur = mn;
                }
            } else {
                buff_min.insert(key.to_string(), mn);
            }
            if let Some(cur) = buff_max.get_mut(key) {
                if mx > *cur {
                    *cur = mx;
                }
            } else {
                buff_max.insert(key.to_string(), mx);
            }
        }
        if let Some(tr) = out.trace {
            if !track_stats {
                for key in BUFF_KEYS {
                    if let Some(arr) = tr.buff_series.get(key) {
                        if !arr.is_empty() {
                            let mut mn = f64::INFINITY;
                            let mut mx = f64::NEG_INFINITY;
                            for v in arr {
                                if *v < mn {
                                    mn = *v;
                                }
                                if *v > mx {
                                    mx = *v;
                                }
                            }
                            buff_min.insert(key.to_string(), mn);
                            buff_max.insert(key.to_string(), mx);
                        }
                    }
                }
            }
            trace_out = Some(tr);
        }
    }
    let mut mean: Vec<f64> = Vec::new();
    let mut p10: Vec<f64> = Vec::new();
    let mut p90: Vec<f64> = Vec::new();
    for s3 in 0..=bins {
        let col: Vec<f64> = kills_at.iter().map(|row| row[s3]).collect();
        let sum: f64 = col.iter().sum();
        mean.push(sum / runs as f64);
        p10.push(pctl(&col, 0.1));
        p90.push(pctl(&col, 0.9));
    }
    let avg_kills = total_kills.iter().sum::<f64>() / runs as f64;
    let mut procs: HashMap<String, f64> = HashMap::new();
    for (k, v) in &proc_agg {
        procs.insert(k.clone(), *v / runs as f64 / t_max.max(1.0));
    }
    let mut buff_stats: HashMap<String, BuffExt> = HashMap::new();
    let mut changed_stats: HashMap<String, BuffExt> = HashMap::new();
    for key in BUFF_KEYS {
        if let Some(mn) = buff_min.get(key) {
            let mx = buff_max.get(key).copied().unwrap_or(*mn);
            let ext = BuffExt { min: *mn, max: mx };
            buff_stats.insert(key.to_string(), ext);
            if mx > *mn {
                changed_stats.insert(key.to_string(), ext);
            }
        }
    }
    if let Some(tr) = trace_out.as_mut() {
        let ttk_avg = if ttks.is_empty() {
            None
        } else {
            Some(ttks.iter().sum::<f64>() / ttks.len() as f64)
        };
        let first_avg = if firsts.is_empty() {
            None
        } else {
            Some(firsts.iter().sum::<f64>() / firsts.len() as f64)
        };
        tr.summary = Some(TraceSummary {
            shots: total_shots / runs as f64,
            crit_rate: if total_hits > 0.0 {
                total_crit / total_hits
            } else {
                0.0
            },
            reload_time: total_reload_time / runs as f64,
            damage: TraceDamage {
                direct: total_direct / runs as f64,
                dot: total_dot / runs as f64,
                arcane: total_arcane / runs as f64,
                magnetic: total_magnetic / runs as f64,
                blast: total_blast / runs as f64,
            },
            procs: procs.clone(),
            kills: avg_kills,
            ttk: ttk_avg,
            first_ttk: first_avg,
            killed_runs: firsts.len() as f64 / runs as f64,
        });
    }
    let steady_ttk = if steady_samples.is_empty() {
        None
    } else {
        Some(steady_samples.iter().sum::<f64>() / steady_samples.len() as f64)
    };
    let ttk_agg = if ttks.is_empty() {
        None
    } else {
        Some(ttks.iter().sum::<f64>() / ttks.len() as f64)
    };
    let first_agg = if firsts.is_empty() {
        None
    } else {
        Some(firsts.iter().sum::<f64>() / firsts.len() as f64)
    };
    let reload_events = trace_out
        .as_ref()
        .map(|t| t.reloads.clone())
        .unwrap_or_default();
    let dmg_per_sec = trace_out
        .as_ref()
        .map(|t| t.dmg_per_sec().clone())
        .unwrap_or_else(|| vec![0.0; bins]);
    FightSimResult {
        runs,
        t_max,
        mean,
        p10,
        p90,
        kills: avg_kills,
        kills_p10: pctl(&total_kills, 0.1),
        kills_p90: pctl(&total_kills, 0.9),
        ttk: ttk_agg,
        first_ttk: first_agg,
        killed_runs: firsts.len() as f64 / runs as f64,
        steady_ttk,
        steady_rate: if let Some(st) = steady_ttk {
            if st > 0.0 { 1.0 / st } else { 0.0 }
        } else {
            0.0
        },
        steady_samples,
        steady_per_run,
        procs,
        reload_events,
        dmg_per_sec,
        buff_stats,
        changed_stats,
        trace: trace_out,
    }
}

/// Web `fightSim(cfg, enemy, env, runs, seed)`.
pub fn fight_sim(
    cfg: &Config,
    enemy: &Value,
    env: &Value,
    runs: usize,
    seed: u32,
) -> FightSimResult {
    run_fight_sim(cfg, enemy, env, runs, seed)
}

/// Web `engageDiscrete(cfg, enemy, env)`.
pub fn engage_discrete(cfg: &Config, enemy: &Value, env: &Value) -> DiscreteResult {
    discrete_sustained(cfg, enemy, env)
}

/// Web `engageDiscreteOnce(cfg, enemy, env)`.
pub fn engage_discrete_once(cfg: &Config, enemy: &Value, env: &Value) -> DiscreteResult {
    discrete_once(cfg, enemy, env)
}

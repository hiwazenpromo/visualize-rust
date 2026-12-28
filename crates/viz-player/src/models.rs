//! Built-in lesson models beyond the golden references: real textbook
//! relations, pure and deterministic, dispatched by slug prefix.
use std::collections::BTreeMap;
use viz_core::SimModel;

fn g(p: &BTreeMap<String, f64>, k: &str, d: f64) -> f64 {
    p.get(k).copied().filter(|v| v.is_finite()).unwrap_or(d)
}
fn out(pairs: &[(&str, f64)]) -> BTreeMap<String, f64> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), if v.is_finite() { *v } else { 0.0 }))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    Heartbeat,
    Inflation,
    Attention,
    Pendulum,
    OhmsLaw,
    Photosynthesis,
    BinarySearch,
    CompoundInterest,
    OrbitGravity,
    SupplyDemand,
    DnaReplication,
    ProjectileMotion,
    IdealGas,
    WaveInterference,
    RecursionTree,
    BayesTheorem,
    PlateTectonics,
    WaterCycle,
    NeuronSignal,
    ImmuneResponse,
    MortgageAmortization,
    QueueingTheory,
    GreenhouseEffect,
    LensOptics,
    SeriesParallelCircuits,
    DopplerEffect,
    AcidBasePh,
    PopulationGrowth,
    PredatorPrey,
    HashTable,
    NeuralNetworkForward,
    BlockchainBlocks,
    SupplyChainBullwhip,
    ThermodynamicsHeatEngine,
    RelativityTimeDilation,
    QuantumSuperposition,
}

impl Builtin {
    pub fn for_slug(slug: &str) -> Option<Self> {
        use Builtin::*;
        let table = [
            ("heartbeat", Heartbeat),
            ("inflation", Inflation),
            ("attention", Attention),
            ("pendulum", Pendulum),
            ("ohms-law", OhmsLaw),
            ("photosynthesis", Photosynthesis),
            ("binary-search", BinarySearch),
            ("compound-interest", CompoundInterest),
            ("orbit-gravity", OrbitGravity),
            ("supply-demand", SupplyDemand),
            ("dna-replication", DnaReplication),
            ("projectile-motion", ProjectileMotion),
            ("ideal-gas", IdealGas),
            ("wave-interference", WaveInterference),
            ("recursion-tree", RecursionTree),
            ("bayes-theorem", BayesTheorem),
            ("plate-tectonics", PlateTectonics),
            ("water-cycle", WaterCycle),
            ("neuron-signal", NeuronSignal),
            ("immune-response", ImmuneResponse),
            ("mortgage-amortization", MortgageAmortization),
            ("queueing-theory", QueueingTheory),
            ("greenhouse-effect", GreenhouseEffect),
            ("lens-optics", LensOptics),
            ("series-parallel-circuits", SeriesParallelCircuits),
            ("doppler-effect", DopplerEffect),
            ("acid-base-ph", AcidBasePh),
            ("population-growth", PopulationGrowth),
            ("predator-prey", PredatorPrey),
            ("hash-table", HashTable),
            ("neural-network-forward", NeuralNetworkForward),
            ("blockchain-blocks", BlockchainBlocks),
            ("supply-chain-bullwhip", SupplyChainBullwhip),
            ("thermodynamics-heat-engine", ThermodynamicsHeatEngine),
            ("relativity-time-dilation", RelativityTimeDilation),
            ("quantum-superposition", QuantumSuperposition),
        ];
        table
            .iter()
            .find(|(prefix, _)| slug.starts_with(prefix))
            .map(|(_, m)| *m)
    }
}

impl SimModel for Builtin {
    fn evaluate(&self, p: &BTreeMap<String, f64>, _t: f64) -> BTreeMap<String, f64> {
        use Builtin::*;
        match self {
            Heartbeat => {
                let bpm = g(p, "bpm", 72.0).clamp(30.0, 200.0);
                let sv = g(p, "strokeVolume", 70.0).clamp(20.0, 150.0);
                out(&[
                    ("cardiacOutput", bpm * sv / 1000.0),
                    ("cycleSec", 60.0 / bpm),
                    ("bpmOut", bpm),
                ])
            }
            Inflation => {
                let r = g(p, "ratePct", 3.0).clamp(-2.0, 30.0) / 100.0;
                let y = g(p, "years", 10.0).clamp(0.0, 50.0);
                let idx = 100.0 * (1.0 + r).powf(y);
                out(&[
                    ("priceIndex", idx),
                    ("purchasingPower", 10_000.0 / idx),
                    ("basketCost", idx),
                ])
            }
            Attention => {
                let n = g(p, "seqLen", 512.0).clamp(8.0, 8192.0);
                let h = g(p, "heads", 8.0).clamp(1.0, 32.0);
                out(&[
                    ("attnWeightsK", h * n * n / 1000.0),
                    ("pairsPerHeadK", n * n / 1000.0),
                    ("headsOut", h),
                ])
            }
            Pendulum => {
                let l = g(p, "lengthM", 1.0).clamp(0.1, 5.0);
                let grav = g(p, "gravity", 9.81).clamp(1.0, 25.0);
                let period = 2.0 * std::f64::consts::PI * (l / grav).sqrt();
                out(&[("periodSec", period), ("freqHz", 1.0 / period)])
            }
            OhmsLaw => {
                let v = g(p, "voltage", 12.0).clamp(0.0, 48.0);
                let r = g(p, "resistance", 6.0).clamp(0.5, 200.0);
                let i = v / r;
                out(&[("currentA", i), ("powerW", v * i)])
            }
            Photosynthesis => {
                let light = g(p, "lightPct", 60.0).clamp(0.0, 100.0);
                let co2 = g(p, "co2Ppm", 420.0).clamp(100.0, 2000.0);
                let rate = 100.0 * (1.0 - (-light / 45.0).exp()) * (co2 / (co2 + 250.0));
                out(&[("ratePct", rate), ("oxygenRel", rate)])
            }
            BinarySearch => {
                let n = g(p, "items", 1024.0).clamp(2.0, 1_000_000.0);
                let steps = n.log2().ceil();
                out(&[
                    ("maxSteps", steps),
                    ("linearSteps", n / 2.0),
                    ("speedup", (n / 2.0) / steps.max(1.0)),
                ])
            }
            CompoundInterest => {
                let r = g(p, "ratePct", 7.0).clamp(0.0, 30.0) / 100.0;
                let y = g(p, "years", 20.0).clamp(0.0, 60.0);
                let mult = (1.0 + r).powf(y);
                out(&[
                    ("multiplier", mult),
                    ("valuePer100", 100.0 * mult),
                    (
                        "doublingYears",
                        if r > 0.0 { 72.0 / (r * 100.0) } else { 0.0 },
                    ),
                ])
            }
            OrbitGravity => {
                let h = g(p, "altitudeKm", 400.0).clamp(160.0, 40000.0);
                let mu = 398_600.0_f64; // km^3/s^2
                let r = 6371.0 + h;
                let v = (mu / r).sqrt();
                let period_min = 2.0 * std::f64::consts::PI * r / v / 60.0;
                out(&[("velocityKmS", v), ("periodMin", period_min)])
            }
            SupplyDemand => {
                let price = g(p, "price", 50.0).clamp(1.0, 200.0);
                let shift = g(p, "demandShift", 0.0).clamp(-50.0, 50.0);
                let qd = (160.0 - price + shift).max(0.0);
                let qs = (20.0 + price).max(0.0);
                out(&[
                    ("quantityDemanded", qd),
                    ("quantitySupplied", qs),
                    ("shortage", qd - qs),
                ])
            }
            DnaReplication => {
                let kb = g(p, "lengthKb", 100.0).clamp(1.0, 5000.0);
                let speed = g(p, "speedBpS", 1000.0).clamp(50.0, 5000.0);
                let secs = kb * 1000.0 / speed;
                out(&[
                    ("timeSec", secs),
                    ("timeMin", secs / 60.0),
                    ("expectedErrors", kb * 1000.0 * 1e-7),
                ])
            }
            ProjectileMotion => {
                // R = v^2 sin(2t)/g, H = (v sin t)^2/(2g), T = 2 v sin t/g.
                let v = g(p, "speedMS", 20.0).clamp(5.0, 60.0);
                let th = g(p, "angleDeg", 45.0).clamp(5.0, 85.0).to_radians();
                let grav = 9.81;
                out(&[
                    ("rangeM", v * v * (2.0 * th).sin() / grav),
                    ("maxHeightM", (v * th.sin()).powi(2) / (2.0 * grav)),
                    ("flightTimeSec", 2.0 * v * th.sin() / grav),
                ])
            }
            IdealGas => {
                // PV = nRT, n = 1 mol, R in L atm/(mol K).
                let t = g(p, "tempK", 300.0).clamp(200.0, 600.0);
                let vol = g(p, "volumeL", 24.6).clamp(5.0, 50.0);
                let atm = 0.082_057 * t / vol;
                out(&[("pressureAtm", atm), ("pressureKPa", atm * 101.325)])
            }
            WaveInterference => {
                // Fringe spacing lambda*L/d, d = 0.25 mm.
                let wl = g(p, "wavelengthNm", 550.0).clamp(380.0, 750.0);
                let dist = g(p, "screenDistM", 1.0).clamp(0.2, 3.0);
                out(&[
                    ("fringeSpacingMm", wl * 1e-9 * dist / 0.25e-3 * 1000.0),
                    ("fringeAngleMrad", wl * 1e-9 / 0.25e-3 * 1000.0),
                ])
            }
            RecursionTree => {
                // Leaves a^d; total (a^(d+1)-1)/(a-1), or d+1 when a = 1.
                let a = g(p, "branching", 2.0).clamp(1.0, 5.0);
                let d = g(p, "depth", 4.0).clamp(1.0, 12.0);
                let total = if (a - 1.0).abs() < 1e-9 {
                    d + 1.0
                } else {
                    (a.powf(d + 1.0) - 1.0) / (a - 1.0)
                };
                out(&[("totalNodes", total), ("leafNodes", a.powf(d))])
            }
            BayesTheorem => {
                // Sensitivity fixed at 90%: P(sick|+) = .9p/(.9p + f(1-p)).
                let prev = g(p, "prevalencePct", 1.0).clamp(0.1, 20.0) / 100.0;
                let fpr = g(p, "falsePositivePct", 9.0).clamp(0.1, 20.0) / 100.0;
                let post = 0.90 * prev / (0.90 * prev + fpr * (1.0 - prev)) * 100.0;
                out(&[("posteriorPct", post), ("falseAlarmPct", 100.0 - post)])
            }
            PlateTectonics => {
                // 1 cm/yr for 1 Myr = 10 km.
                let rate = g(p, "rateCmYr", 5.0).clamp(1.0, 15.0);
                let myr = g(p, "yearsMyr", 10.0).clamp(1.0, 200.0);
                let km = rate * myr * 10.0;
                out(&[("displacementKm", km), ("displacementMi", km * 0.621_371)])
            }
            WaterCycle => {
                // Water balance P = Q + I at zero storage change.
                let rain = g(p, "rainfallMmYr", 1000.0).clamp(200.0, 3000.0);
                let share = g(p, "runoffPct", 40.0).clamp(5.0, 80.0) / 100.0;
                out(&[
                    ("runoffMm", rain * share),
                    ("infiltrationMm", rain * (1.0 - share)),
                ])
            }
            NeuronSignal => {
                // Nernst E = 61.5 log10([K]out/[K]in) mV at 37 C.
                let k_out = g(p, "kOutMm", 5.0).clamp(1.0, 20.0);
                let k_in = g(p, "kInMm", 140.0).clamp(50.0, 200.0);
                let e = 61.5 * (k_out / k_in).log10();
                out(&[("nernstMv", e), ("drivingForceMv", -70.0 - e)])
            }
            ImmuneResponse => {
                // Clonal expansion N = 2^(t/Td) from one founding cell.
                let days = g(p, "days", 5.0).clamp(0.0, 10.0);
                let doubling = g(p, "doublingHours", 12.0).clamp(6.0, 24.0);
                let doublings = days * 24.0 / doubling;
                out(&[
                    ("cloneCells", 2.0_f64.powf(doublings)),
                    ("doublings", doublings),
                ])
            }
            MortgageAmortization => {
                // M = P r(1+r)^n/((1+r)^n-1), n = 360 monthly payments.
                let principal = g(p, "principalUsd", 300_000.0).clamp(50_000.0, 1_000_000.0);
                let r = g(p, "ratePct", 6.0).clamp(0.0, 15.0) / 100.0 / 12.0;
                let n = 360.0;
                let payment = if r > 0.0 {
                    principal * r * (1.0 + r).powf(n) / ((1.0 + r).powf(n) - 1.0)
                } else {
                    principal / n
                };
                out(&[
                    ("monthlyPayment", payment),
                    ("totalInterest", payment * n - principal),
                ])
            }
            QueueingTheory => {
                // M/M/1: rho = lambda/mu, W = 1/(mu-lambda), L = lambda W.
                // Arrivals capped at 99% of service (stable queue only).
                let mu = g(p, "servicePerHour", 50.0).clamp(10.0, 100.0);
                let lambda = g(p, "arrivalPerHour", 40.0).clamp(1.0, 95.0).min(0.99 * mu);
                out(&[
                    ("utilizationPct", lambda / mu * 100.0),
                    ("waitMin", 60.0 / (mu - lambda)),
                    ("avgInSystem", lambda / (mu - lambda)),
                ])
            }
            GreenhouseEffect => {
                // Te = [S0(1-a)/(4 sigma)]^1/4; +33 K greenhouse offset.
                let solar = g(p, "solarConstant", 1361.0).clamp(1000.0, 1600.0);
                let albedo = g(p, "albedoPct", 30.0).clamp(0.0, 60.0) / 100.0;
                let sigma = 5.670_374_419e-8;
                let te = (solar * (1.0 - albedo) / (4.0 * sigma)).powf(0.25);
                out(&[("equilibriumK", te), ("surfaceEstK", te + 33.0)])
            }
            LensOptics => {
                // Thin lens 1/f = 1/do + 1/di, m = -di/do. Real-image
                // regime: object held beyond the focal point.
                let f = g(p, "focalCm", 10.0).clamp(5.0, 50.0);
                let do_cm = g(p, "objectCm", 30.0).clamp(6.0, 100.0).max(f + 1.0);
                let di = f * do_cm / (do_cm - f);
                out(&[("imageCm", di), ("magnification", -di / do_cm)])
            }
            SeriesParallelCircuits => {
                // Rs = R1+R2; 1/Rp = 1/R1 + 1/R2; current at 12 V.
                let r1 = g(p, "r1Ohm", 10.0).clamp(1.0, 100.0);
                let r2 = g(p, "r2Ohm", 20.0).clamp(1.0, 100.0);
                let rp = r1 * r2 / (r1 + r2);
                out(&[
                    ("seriesOhms", r1 + r2),
                    ("parallelOhms", rp),
                    ("parallelCurrentA", 12.0 / rp),
                ])
            }
            DopplerEffect => {
                // Approaching source f' = f v/(v-vs), v = 343 m/s.
                let vs = g(p, "sourceSpeedMS", 34.0).clamp(0.0, 100.0);
                let f = g(p, "freqHz", 440.0).clamp(100.0, 1000.0);
                let observed = f * 343.0 / (343.0 - vs);
                out(&[
                    ("observedHz", observed),
                    ("shiftPct", (observed / f - 1.0) * 100.0),
                ])
            }
            AcidBasePh => {
                // Equal volumes: excess = |Ca-Cb|/2; pH + pOH = 14.
                let acid = g(p, "acidM", 0.02).clamp(0.0, 0.1);
                let base = g(p, "baseM", 0.01).clamp(0.0, 0.1);
                let net = (acid - base) / 2.0;
                let ph = if net > 1e-12 {
                    -net.log10()
                } else if net < -1e-12 {
                    14.0 + (-net).log10()
                } else {
                    7.0
                }
                .clamp(0.0, 14.0);
                out(&[("ph", ph), ("poh", 14.0 - ph)])
            }
            PopulationGrowth => {
                // Logistic N = K/(1+((K-N0)/N0)e^-rt), K=10000, N0=100.
                let r = g(p, "growthRatePct", 10.0).clamp(1.0, 50.0) / 100.0;
                let years = g(p, "years", 20.0).clamp(0.0, 100.0);
                let (k, n0) = (10_000.0, 100.0);
                let pop = k / (1.0 + ((k - n0) / n0) * (-r * years).exp());
                out(&[("population", pop), ("pctOfCapacity", pop / k * 100.0)])
            }
            PredatorPrey => {
                // Lotka-Volterra equilibrium x*=g/d, y*=a/b with
                // b = 0.02, d = 0.01; period approx 2pi/sqrt(a g).
                let a = g(p, "preyBirthRate", 1.0).clamp(0.1, 2.0);
                let gam = g(p, "predatorDeathRate", 0.5).clamp(0.1, 2.0);
                out(&[
                    ("equilibriumPrey", gam / 0.01),
                    ("equilibriumPredators", a / 0.02),
                    (
                        "cyclePeriodYears",
                        2.0 * std::f64::consts::PI / (a * gam).sqrt(),
                    ),
                ])
            }
            HashTable => {
                // Chaining: alpha = n/m, probes ~ 1+alpha/2, empty e^-alpha.
                let items = g(p, "items", 700.0).clamp(10.0, 10_000.0);
                let buckets = g(p, "buckets", 1000.0).clamp(100.0, 10_000.0);
                let alpha = items / buckets;
                out(&[
                    ("loadFactor", alpha),
                    ("expectedProbes", 1.0 + alpha / 2.0),
                    ("emptyBucketPct", (-alpha).exp() * 100.0),
                ])
            }
            NeuralNetworkForward => {
                // One sigmoid neuron, bias fixed at -1.
                let x = g(p, "inputX", 1.0).clamp(-5.0, 5.0);
                let w = g(p, "weight", 2.0).clamp(-3.0, 3.0);
                let z = w * x - 1.0;
                out(&[
                    ("activation", 1.0 / (1.0 + (-z).exp())),
                    ("preActivation", z),
                ])
            }
            BlockchainBlocks => {
                // Success prob 2^-bits per hash; expected attempts 2^bits.
                let bits = g(p, "leadingZeroBits", 20.0).clamp(8.0, 32.0);
                let rate = g(p, "hashRateMHs", 100.0).clamp(1.0, 1000.0);
                let attempts = 2.0_f64.powf(bits);
                out(&[
                    ("expectedAttempts", attempts),
                    ("expectedSec", attempts / (rate * 1e6)),
                ])
            }
            SupplyChainBullwhip => {
                // Variance ratio 1 + 2L/p + 2(L/p)^2 (Chen et al.).
                let lead = g(p, "leadTimeWeeks", 4.0).clamp(1.0, 12.0);
                let window = g(p, "forecastWindowWeeks", 10.0).clamp(2.0, 52.0);
                let ratio = 1.0 + 2.0 * lead / window + 2.0 * (lead / window).powi(2);
                out(&[("varianceRatio", ratio), ("sdRatio", ratio.sqrt())])
            }
            ThermodynamicsHeatEngine => {
                // Carnot eta = 1 - Tc/Th; cold side capped below hot.
                let hot = g(p, "hotK", 600.0).clamp(300.0, 1200.0);
                let cold = g(p, "coldK", 300.0).clamp(200.0, 600.0).min(0.99 * hot);
                out(&[
                    ("efficiencyPct", (1.0 - cold / hot) * 100.0),
                    ("rejectedPct", cold / hot * 100.0),
                ])
            }
            RelativityTimeDilation => {
                // gamma = 1/sqrt(1-beta^2); traveler time = Earth/gamma.
                let beta = g(p, "velocityPctC", 80.0).clamp(0.0, 99.0) / 100.0;
                let earth = g(p, "earthYears", 10.0).clamp(1.0, 50.0);
                let gamma = 1.0 / (1.0 - beta * beta).sqrt();
                out(&[("gamma", gamma), ("travelerYears", earth / gamma)])
            }
            QuantumSuperposition => {
                // Born rule P(1) = sin^2(theta/2).
                let theta = g(p, "thetaDeg", 60.0).clamp(0.0, 180.0).to_radians();
                let shots = g(p, "measurements", 1000.0).clamp(10.0, 10_000.0);
                let p1 = (theta / 2.0).sin().powi(2);
                out(&[("probOnePct", p1 * 100.0), ("expectedOnes", p1 * shots)])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ev(m: Builtin, pairs: &[(&str, f64)]) -> BTreeMap<String, f64> {
        m.evaluate(
            &pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
            0.0,
        )
    }
    #[test]
    fn reference_values() {
        // 72 bpm x 70 ml = 5.04 L/min resting cardiac output.
        assert!(
            (ev(Builtin::Heartbeat, &[("bpm", 72.0), ("strokeVolume", 70.0)])["cardiacOutput"]
                - 5.04)
                .abs()
                < 1e-9
        );
        // 1 m pendulum on Earth: ~2.006 s.
        assert!(
            (ev(Builtin::Pendulum, &[("lengthM", 1.0), ("gravity", 9.81)])["periodSec"] - 2.006)
                .abs()
                < 0.01
        );
        // 12 V / 6 ohm = 2 A, 24 W.
        let o = ev(Builtin::OhmsLaw, &[("voltage", 12.0), ("resistance", 6.0)]);
        assert_eq!((o["currentA"], o["powerW"]), (2.0, 24.0));
        // ISS-like 400 km: ~7.67 km/s, ~92.6 min.
        let o = ev(Builtin::OrbitGravity, &[("altitudeKm", 400.0)]);
        assert!((o["velocityKmS"] - 7.67).abs() < 0.02 && (o["periodMin"] - 92.6).abs() < 0.5);
        // 1024 items: 10 binary steps.
        assert_eq!(
            ev(Builtin::BinarySearch, &[("items", 1024.0)])["maxSteps"],
            10.0
        );
        // Hostile params never yield non-finite outputs.
        for m in [Builtin::Heartbeat, Builtin::Inflation, Builtin::Attention] {
            let o = ev(m, &[("bpm", f64::NAN), ("ratePct", f64::INFINITY)]);
            assert!(o.values().all(|v| v.is_finite()));
        }
    }

    #[test]
    fn reference_values_expanded() {
        use Builtin::*;
        // 20 m/s at 45 deg: R = 40.77 m, H = 10.19 m, T = 2.883 s.
        let o = ev(ProjectileMotion, &[("speedMS", 20.0), ("angleDeg", 45.0)]);
        assert!((o["rangeM"] - 40.775).abs() < 0.01);
        assert!((o["maxHeightM"] - 10.194).abs() < 0.01);
        assert!((o["flightTimeSec"] - 2.883).abs() < 0.01);
        // STP: 1 mol at 273.15 K in 22.414 L is 1 atm = 101.325 kPa.
        let o = ev(IdealGas, &[("tempK", 273.15), ("volumeL", 22.414)]);
        assert!((o["pressureAtm"] - 1.0).abs() < 0.001);
        assert!((o["pressureKPa"] - 101.325).abs() < 0.1);
        // 550 nm, L = 1 m, d = 0.25 mm: fringe spacing 2.2 mm.
        let o = ev(
            WaveInterference,
            &[("wavelengthNm", 550.0), ("screenDistM", 1.0)],
        );
        assert!((o["fringeSpacingMm"] - 2.2).abs() < 1e-9);
        // Binary tree depth 4: 31 total nodes, 16 leaves.
        let o = ev(RecursionTree, &[("branching", 2.0), ("depth", 4.0)]);
        assert_eq!((o["totalNodes"], o["leafNodes"]), (31.0, 16.0));
        // Classic screening: 1% prevalence, 90% sensitivity, 9% FPR
        // gives only ~9.17% posterior.
        let o = ev(
            BayesTheorem,
            &[("prevalencePct", 1.0), ("falsePositivePct", 9.0)],
        );
        assert!((o["posteriorPct"] - 9.174).abs() < 0.01);
        // 5 cm/yr for 10 Myr = 500 km.
        let o = ev(PlateTectonics, &[("rateCmYr", 5.0), ("yearsMyr", 10.0)]);
        assert_eq!(o["displacementKm"], 500.0);
        // 1000 mm rain, 40% runoff: 400 runoff / 600 infiltration.
        let o = ev(WaterCycle, &[("rainfallMmYr", 1000.0), ("runoffPct", 40.0)]);
        assert_eq!((o["runoffMm"], o["infiltrationMm"]), (400.0, 600.0));
        // K+ 5 mM out / 140 mM in: Nernst about -89.0 mV.
        let o = ev(NeuronSignal, &[("kOutMm", 5.0), ("kInMm", 140.0)]);
        assert!((o["nernstMv"] + 89.0).abs() < 0.1);
        assert!((o["drivingForceMv"] - 19.0).abs() < 0.1);
        // 7 days at 8 h doubling = 21 doublings = 2,097,152 cells.
        let o = ev(ImmuneResponse, &[("days", 7.0), ("doublingHours", 8.0)]);
        assert_eq!(o["cloneCells"], 2_097_152.0);
        // $300k, 6%, 30 yr: $1798.65/mo, $347,515 total interest.
        let o = ev(
            MortgageAmortization,
            &[("principalUsd", 300_000.0), ("ratePct", 6.0)],
        );
        assert!((o["monthlyPayment"] - 1798.65).abs() < 0.01);
        assert!((o["totalInterest"] - 347_514.57).abs() < 1.0);
        // M/M/1 lambda 40, mu 50: rho 80%, W 6 min, L 4.
        let o = ev(
            QueueingTheory,
            &[("arrivalPerHour", 40.0), ("servicePerHour", 50.0)],
        );
        assert_eq!(
            (o["utilizationPct"], o["waitMin"], o["avgInSystem"]),
            (80.0, 6.0, 4.0)
        );
        // Earth: Te ~254.6 K, surface estimate ~287.6 K with +33 K.
        let o = ev(
            GreenhouseEffect,
            &[("solarConstant", 1361.0), ("albedoPct", 30.0)],
        );
        assert!((o["equilibriumK"] - 254.58).abs() < 0.1);
        assert!((o["surfaceEstK"] - 287.58).abs() < 0.1);
        // f = 10 cm, do = 30 cm: di = 15 cm, m = -0.5.
        let o = ev(LensOptics, &[("focalCm", 10.0), ("objectCm", 30.0)]);
        assert_eq!((o["imageCm"], o["magnification"]), (15.0, -0.5));
        // 10 + 20 ohm: series 30, parallel 6.667, 1.8 A at 12 V.
        let o = ev(SeriesParallelCircuits, &[("r1Ohm", 10.0), ("r2Ohm", 20.0)]);
        assert_eq!(o["seriesOhms"], 30.0);
        assert!((o["parallelOhms"] - 6.667).abs() < 0.001);
        assert!((o["parallelCurrentA"] - 1.8).abs() < 1e-9);
        // 440 Hz source approaching at 34.3 m/s: 488.89 Hz.
        let o = ev(DopplerEffect, &[("sourceSpeedMS", 34.3), ("freqHz", 440.0)]);
        assert!((o["observedHz"] - 488.889).abs() < 0.01);
        // 0.02 M acid + 0.01 M base, equal volumes: pH 2.301.
        let o = ev(AcidBasePh, &[("acidM", 0.02), ("baseM", 0.01)]);
        assert!((o["ph"] - 2.301).abs() < 0.001);
        assert!((o["poh"] - 11.699).abs() < 0.001);
        // Logistic K=10000, N0=100, r=10%, t=20: N ~694.5.
        let o = ev(
            PopulationGrowth,
            &[("growthRatePct", 10.0), ("years", 20.0)],
        );
        assert!((o["population"] - 694.53).abs() < 0.1);
        // LV a=1.0, g=0.5: prey 50, predators 50, period ~8.886 yr.
        let o = ev(
            PredatorPrey,
            &[("preyBirthRate", 1.0), ("predatorDeathRate", 0.5)],
        );
        assert_eq!(
            (o["equilibriumPrey"], o["equilibriumPredators"]),
            (50.0, 50.0)
        );
        assert!((o["cyclePeriodYears"] - 8.886).abs() < 0.01);
        // 700 items / 1000 buckets: alpha 0.7, probes 1.35, ~49.66% empty.
        let o = ev(HashTable, &[("items", 700.0), ("buckets", 1000.0)]);
        assert!((o["loadFactor"] - 0.7).abs() < 1e-9);
        assert!((o["expectedProbes"] - 1.35).abs() < 1e-9);
        assert!((o["emptyBucketPct"] - 49.659).abs() < 0.01);
        // Sigmoid neuron x=1, w=2, bias -1: z=1, y=0.731059.
        let o = ev(NeuralNetworkForward, &[("inputX", 1.0), ("weight", 2.0)]);
        assert!((o["activation"] - 0.731_059).abs() < 1e-6);
        // 20 zero bits at 100 MH/s: 1,048,576 attempts, 0.010486 s.
        let o = ev(
            BlockchainBlocks,
            &[("leadingZeroBits", 20.0), ("hashRateMHs", 100.0)],
        );
        assert_eq!(o["expectedAttempts"], 1_048_576.0);
        assert!((o["expectedSec"] - 0.010_486).abs() < 1e-6);
        // Bullwhip L=4, p=10: variance ratio 2.12.
        let o = ev(
            SupplyChainBullwhip,
            &[("leadTimeWeeks", 4.0), ("forecastWindowWeeks", 10.0)],
        );
        assert!((o["varianceRatio"] - 2.12).abs() < 1e-9);
        // Carnot 600 K / 300 K: 50% efficiency.
        let o = ev(
            ThermodynamicsHeatEngine,
            &[("hotK", 600.0), ("coldK", 300.0)],
        );
        assert_eq!(o["efficiencyPct"], 50.0);
        // 0.8c for 10 Earth years: gamma 5/3, traveler 6 years.
        let o = ev(
            RelativityTimeDilation,
            &[("velocityPctC", 80.0), ("earthYears", 10.0)],
        );
        assert!((o["gamma"] - 5.0 / 3.0).abs() < 1e-9);
        assert!((o["travelerYears"] - 6.0).abs() < 1e-9);
        // Qubit theta 60 deg: P(1) = 25%, 250 of 1000 shots.
        let o = ev(
            QuantumSuperposition,
            &[("thetaDeg", 60.0), ("measurements", 1000.0)],
        );
        assert!((o["probOnePct"] - 25.0).abs() < 1e-9);
        assert!((o["expectedOnes"] - 250.0).abs() < 1e-9);
    }

    #[test]
    #[allow(clippy::type_complexity)] // table-driven challenge cases
    fn expanded_challenges_reachable_and_hostile_safe() {
        use Builtin::*;
        // Each lesson's challenge target range is reachable in-range.
        let cases: &[(Builtin, &[(&str, f64)], &str, f64, f64)] = &[
            (
                ProjectileMotion,
                &[("speedMS", 60.0), ("angleDeg", 45.0)],
                "rangeM",
                100.0,
                500.0,
            ),
            (
                IdealGas,
                &[("tempK", 600.0), ("volumeL", 5.0)],
                "pressureAtm",
                2.0,
                20.0,
            ),
            (
                WaveInterference,
                &[("wavelengthNm", 750.0), ("screenDistM", 3.0)],
                "fringeSpacingMm",
                5.0,
                20.0,
            ),
            (
                RecursionTree,
                &[("branching", 2.0), ("depth", 10.0)],
                "totalNodes",
                1000.0,
                1e9,
            ),
            (
                BayesTheorem,
                &[("prevalencePct", 10.0), ("falsePositivePct", 1.0)],
                "posteriorPct",
                50.0,
                100.0,
            ),
            (
                PlateTectonics,
                &[("rateCmYr", 10.0), ("yearsMyr", 50.0)],
                "displacementKm",
                2000.0,
                50000.0,
            ),
            (
                WaterCycle,
                &[("rainfallMmYr", 3000.0), ("runoffPct", 80.0)],
                "runoffMm",
                1000.0,
                3000.0,
            ),
            (
                NeuronSignal,
                &[("kOutMm", 20.0), ("kInMm", 50.0)],
                "nernstMv",
                -50.0,
                50.0,
            ),
            (
                ImmuneResponse,
                &[("days", 7.0), ("doublingHours", 6.0)],
                "cloneCells",
                1e8,
                2e12,
            ),
            (
                MortgageAmortization,
                &[("principalUsd", 100_000.0), ("ratePct", 3.0)],
                "monthlyPayment",
                0.0,
                1000.0,
            ),
            (
                QueueingTheory,
                &[("arrivalPerHour", 45.0), ("servicePerHour", 50.0)],
                "utilizationPct",
                90.0,
                99.0,
            ),
            (
                GreenhouseEffect,
                &[("solarConstant", 1600.0), ("albedoPct", 0.0)],
                "surfaceEstK",
                300.0,
                360.0,
            ),
            (
                LensOptics,
                &[("focalCm", 10.0), ("objectCm", 15.0)],
                "magnification",
                -20.0,
                -1.0,
            ),
            (
                SeriesParallelCircuits,
                &[("r1Ohm", 2.0), ("r2Ohm", 2.0)],
                "parallelOhms",
                0.0,
                2.0,
            ),
            (
                DopplerEffect,
                &[("sourceSpeedMS", 34.0), ("freqHz", 1000.0)],
                "observedHz",
                600.0,
                2000.0,
            ),
            (
                AcidBasePh,
                &[("acidM", 0.0), ("baseM", 0.1)],
                "ph",
                12.0,
                14.0,
            ),
            (
                PopulationGrowth,
                &[("growthRatePct", 25.0), ("years", 50.0)],
                "population",
                9000.0,
                10000.0,
            ),
            (
                PredatorPrey,
                &[("preyBirthRate", 1.0), ("predatorDeathRate", 1.5)],
                "equilibriumPrey",
                100.0,
                300.0,
            ),
            (
                HashTable,
                &[("items", 4000.0), ("buckets", 1000.0)],
                "expectedProbes",
                3.0,
                60.0,
            ),
            (
                NeuralNetworkForward,
                &[("inputX", 3.0), ("weight", 2.0)],
                "activation",
                0.95,
                1.0,
            ),
            (
                BlockchainBlocks,
                &[("leadingZeroBits", 32.0), ("hashRateMHs", 10.0)],
                "expectedSec",
                60.0,
                10000.0,
            ),
            (
                SupplyChainBullwhip,
                &[("leadTimeWeeks", 12.0), ("forecastWindowWeeks", 4.0)],
                "varianceRatio",
                5.0,
                100.0,
            ),
            (
                ThermodynamicsHeatEngine,
                &[("hotK", 1200.0), ("coldK", 300.0)],
                "efficiencyPct",
                70.0,
                100.0,
            ),
            (
                RelativityTimeDilation,
                &[("velocityPctC", 98.0), ("earthYears", 10.0)],
                "gamma",
                5.0,
                10.0,
            ),
            (
                QuantumSuperposition,
                &[("thetaDeg", 150.0), ("measurements", 1000.0)],
                "probOnePct",
                90.0,
                100.0,
            ),
        ];
        assert_eq!(cases.len(), 25);
        for (m, params, key, lo, hi) in cases {
            let v = ev(*m, params)[*key];
            assert!(
                (*lo..=*hi).contains(&v),
                "{m:?} {key}={v} not in [{lo},{hi}]"
            );
            // Hostile params never yield non-finite outputs.
            let o = ev(
                *m,
                &[
                    ("speedMS", f64::NAN),
                    ("tempK", f64::INFINITY),
                    ("arrivalPerHour", f64::NEG_INFINITY),
                    ("acidM", f64::NAN),
                    ("velocityPctC", f64::INFINITY),
                ],
            );
            assert!(o.values().all(|x| x.is_finite()), "{m:?} hostile");
        }
        // Slug dispatch resolves every new lesson.
        for slug in [
            "projectile-motion",
            "ideal-gas",
            "wave-interference",
            "recursion-tree",
            "bayes-theorem",
            "plate-tectonics",
            "water-cycle",
            "neuron-signal",
            "immune-response",
            "mortgage-amortization",
            "queueing-theory",
            "greenhouse-effect",
            "lens-optics",
            "series-parallel-circuits",
            "doppler-effect",
            "acid-base-ph",
            "population-growth",
            "predator-prey",
            "hash-table",
            "neural-network-forward",
            "blockchain-blocks",
            "supply-chain-bullwhip",
            "thermodynamics-heat-engine",
            "relativity-time-dilation",
            "quantum-superposition",
        ] {
            assert!(Builtin::for_slug(slug).is_some(), "{slug}");
        }
    }
}

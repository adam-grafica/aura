//! Port exacto de `Governor` + `FluidityGuard` del oráculo .NET.
//!
//! La decisión es función pura de la configuración, la secuencia de sensores y el reloj:
//! no hay reloj interno ni estado global. Cada `tick` recibe el instante y el snapshot,
//! y devuelve la decisión completa que el oráculo publicaba, incluida la razón y las
//! llamadas al actuador. El actuador del replay es [`DryRunActuator`]: registra lo que
//! haría y no toca el sistema.
//!
//! El tiempo se maneja en milisegundos desde un origen fijo; las diferencias se hacen
//! con `saturating_sub` para no poder desbordar.

use crate::corpus::{Config, Mode};
use crate::snapshot::{Sensors, Source};

/// Nivel de fluidez, mismo orden y cadenas que `FluidityLevel` del oráculo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fluidity {
    /// Sin presión.
    #[default]
    Calm,
    /// Presión alta: la interfaz responde con retrasos breves.
    Elevated,
    /// Presión crítica: la entrada del usuario llega tarde.
    Critical,
}

impl Fluidity {
    /// Cadena exacta del oráculo.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Calm => "Calm",
            Self::Elevated => "Elevated",
            Self::Critical => "Critical",
        }
    }

    /// Nivel desde la cadena del oráculo; `None` si no es una conocida.
    #[must_use]
    #[allow(dead_code)]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "Calm" => Some(Self::Calm),
            "Elevated" => Some(Self::Elevated),
            "Critical" => Some(Self::Critical),
            _ => None,
        }
    }

    /// Orden numérico, para comparar niveles.
    #[must_use]
    fn rank(self) -> u8 {
        match self {
            Self::Calm => 0,
            Self::Elevated => 1,
            Self::Critical => 2,
        }
    }
}

/// Perfil de energía, mismos nombres que `PowerProfile` del oráculo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PowerProfile {
    /// Ahorro máximo.
    #[default]
    Eco,
    /// Equilibrio (overlay vacío de Windows).
    Balanced,
    /// Rendimiento máximo.
    Performance,
}

impl PowerProfile {
    /// Cadena exacta del oráculo.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Eco => "Eco",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    /// Perfil desde la cadena del oráculo; `None` si no es una conocida.
    #[must_use]
    #[allow(dead_code)]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "Eco" => Some(Self::Eco),
            "Balanced" => Some(Self::Balanced),
            "Performance" => Some(Self::Performance),
            _ => None,
        }
    }
}

/// GUID fijos del overlay tal como `OverlayGuids.cs`.
pub mod overlay_guids {
    /// Overlay vacío de Windows: equilibrio.
    pub const BALANCED: &str = "00000000-0000-0000-0000-000000000000";
    /// Overlay de rendimiento.
    pub const PERFORMANCE: &str = "ded574b5-45a0-4f42-8737-46345c09c238";
    /// Overlay de ahorro.
    pub const ECO: &str = "961cc777-2547-4f9d-8174-7d86181b8a7a";
}

/// Nivel de prioridad del primer plano, como `ForegroundBoostLevel` del oráculo.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BoostLevel {
    /// Prioridad por encima de lo normal.
    #[default]
    AboveNormal,
    /// Prioridad alta.
    High,
}

impl BoostLevel {
    /// Cadena exacta del oráculo.
    #[must_use]
    fn as_str(self) -> &'static str {
        match self {
            Self::AboveNormal => "AboveNormal",
            Self::High => "High",
        }
    }
}

/// La decisión completa de un tick, campo a campo, como en `CorpusDecision`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Decision {
    /// Modo del tick.
    pub mode: Mode,
    /// Perfil vigente.
    pub profile: PowerProfile,
    /// Perfil deseado por el gobernador.
    pub desired_profile: PowerProfile,
    /// Nivel de fluidez.
    pub fluidity: Fluidity,
    /// Brillo objetivo; `None` si Aura cede el control.
    pub brightness_target: Option<i32>,
    /// Si se aplicó el brillo en este tick.
    pub brightness_applied: bool,
    /// Si el control del brillo es manual.
    pub brightness_manual: bool,
    /// Si el `EcoQoS` de fondo se pidió.
    pub eco_qos_enabled: bool,
    /// Si el `EcoQoS` quedó bajo presión.
    pub eco_qos_under_pressure: bool,
    /// Si el primer plano pidió prioridad.
    pub boost_wanted: bool,
    /// Nivel de prioridad configurado.
    pub boost_level: BoostLevel,
    /// Si se pidió hibernación.
    pub hibernate_requested: bool,
    /// Motivo exacto del último cambio de perfil.
    pub reason: String,
    /// Llamadas al actuador en este tick, en orden.
    pub actuator_calls: Vec<String>,
}

impl Decision {
    /// Estado antes del primer tick: como `GovernorDecision.Initial` del oráculo.
    #[must_use]
    pub fn initial() -> Self {
        Self {
            mode: Mode::Auto,
            profile: PowerProfile::Eco,
            desired_profile: PowerProfile::Eco,
            fluidity: Fluidity::Calm,
            brightness_target: None,
            brightness_applied: false,
            brightness_manual: false,
            eco_qos_enabled: false,
            eco_qos_under_pressure: false,
            boost_wanted: false,
            boost_level: BoostLevel::AboveNormal,
            hibernate_requested: false,
            reason: "inicio".to_string(),
            actuator_calls: Vec::new(),
        }
    }

    /// Pares campo/valor en el orden exacto de `Describe()` del oráculo.
    #[must_use]
    pub fn describe(&self) -> [(&'static str, String); 14] {
        [
            ("mode", self.mode.as_str().to_string()),
            ("profile", self.profile.as_str().to_string()),
            ("desiredProfile", self.desired_profile.as_str().to_string()),
            ("fluidity", self.fluidity.as_str().to_string()),
            (
                "brightnessTarget",
                self.brightness_target
                    .map_or_else(|| "null".to_string(), |v| v.to_string()),
            ),
            ("brightnessApplied", self.brightness_applied.to_string()),
            ("brightnessManual", self.brightness_manual.to_string()),
            ("ecoQosEnabled", self.eco_qos_enabled.to_string()),
            (
                "ecoQosUnderPressure",
                self.eco_qos_under_pressure.to_string(),
            ),
            ("boostWanted", self.boost_wanted.to_string()),
            ("boostLevel", self.boost_level.as_str().to_string()),
            ("hibernateRequested", self.hibernate_requested.to_string()),
            ("reason", self.reason.clone()),
            ("actuatorCalls", self.actuator_calls.join("|")),
        ]
    }
}

/// Umbrales de fluidez, como `FluidityThresholds` del oráculo.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FluidityThresholds {
    /// Cola para pasar a alta.
    elevated_queue: f64,
    /// Cola para pasar a crítica.
    critical_queue: f64,
    /// DPC para pasar a alta.
    elevated_dpc: f64,
    /// DPC para pasar a crítica.
    critical_dpc: f64,
    /// Por debajo de esto se considera normalizado.
    release_queue: f64,
    /// DPC de liberación.
    release_dpc: f64,
    /// Presión sostenida para escalar, en ms.
    enter_dwell_ms: i128,
    /// Calma sostenida para soltar, en ms.
    release_dwell_ms: i128,
}

impl Default for FluidityThresholds {
    fn default() -> Self {
        Self {
            elevated_queue: 4.0,
            critical_queue: 8.0,
            elevated_dpc: 5.0,
            critical_dpc: 12.0,
            release_queue: 2.0,
            release_dpc: 2.0,
            enter_dwell_ms: 3_000_000_000,
            release_dwell_ms: 15_000_000_000,
        }
    }
}

impl FluidityThresholds {
    /// Umbrales desde la configuración del oráculo.
    fn from_config(config: &Config) -> Self {
        Self {
            elevated_queue: config.pressure_elevated_queue_length,
            critical_queue: config.pressure_critical_queue_length,
            elevated_dpc: config.pressure_elevated_dpc_percent,
            critical_dpc: config.pressure_critical_dpc_percent,
            release_queue: 2.0,
            release_dpc: 2.0,
            enter_dwell_ms: config.pressure_enter_dwell_ms * 1_000_000,
            release_dwell_ms: config.pressure_release_dwell_ms * 1_000_000,
        }
    }
}

/// Guardián de fluidez: máquina de estados pura, sin reloj propio.
///
/// Recibe la hora y las muestras, así que se puede probar sin esperar minutos reales.
/// Es fail-open: sin dato no se actúa, nunca se limita por suposición.
#[derive(Clone, Debug)]
pub struct FluidityGuard {
    thresholds: FluidityThresholds,
    level: Fluidity,
    pending_since: Option<i128>,
}

impl Default for FluidityGuard {
    fn default() -> Self {
        Self {
            thresholds: FluidityThresholds::default(),
            level: Fluidity::Calm,
            pending_since: None,
        }
    }
}

impl FluidityGuard {
    /// Guardián con los umbrales de la configuración del oráculo.
    #[must_use]
    pub fn with_config(config: &Config) -> Self {
        Self {
            thresholds: FluidityThresholds::from_config(config),
            ..Self::default()
        }
    }

    /// Nivel actual.
    #[must_use]
    pub fn level(&self) -> Fluidity {
        self.level
    }

    /// Clasificación instantánea, sin histéresis, con los umbrales dados.
    #[must_use]
    pub(crate) fn classify_instant(
        queue: Option<f64>,
        dpc: Option<f64>,
        t: &FluidityThresholds,
    ) -> Fluidity {
        let dpc = dpc.unwrap_or(0.0);
        if matches!(queue, Some(q) if q >= t.critical_queue) || dpc >= t.critical_dpc {
            return Fluidity::Critical;
        }
        if matches!(queue, Some(q) if q >= t.elevated_queue) || dpc >= t.elevated_dpc {
            return Fluidity::Elevated;
        }
        Fluidity::Calm
    }

    /// Avanza la máquina de estados con una muestra y el instante actual.
    pub fn update(&mut self, queue: Option<f64>, dpc: Option<f64>, now: i128) -> Fluidity {
        // Sin dato no se actúa: fail-open.
        if queue.is_none() && dpc.is_none() {
            return self.level;
        }

        let target = self.classify_with_band(queue, dpc);
        let Some(target) = target else {
            // Banda de histeresis: ni sube ni baja, simplemente mantiene.
            self.pending_since = None;
            return self.level;
        };

        if target == self.level {
            self.pending_since = None;
            return self.level;
        }

        let dwell = if target.rank() > self.level.rank() {
            self.thresholds.enter_dwell_ms
        } else {
            self.thresholds.release_dwell_ms
        };
        let since = *self.pending_since.get_or_insert(now);
        if now.saturating_sub(since) < dwell {
            return self.level;
        }

        self.level = target;
        self.pending_since = None;
        self.level
    }

    /// Clasificación con banda de liberación: entre "normalizado" y el umbral de
    /// entrada no cambia nada.
    fn classify_with_band(&self, queue: Option<f64>, dpc: Option<f64>) -> Option<Fluidity> {
        let instantaneous = Self::classify_instant(queue, dpc, &self.thresholds);
        if instantaneous != Fluidity::Calm {
            return Some(instantaneous);
        }
        let dpc = dpc.unwrap_or(0.0);
        let queue_calm = match queue {
            None => true,
            Some(q) => q < self.thresholds.release_queue,
        };
        if queue_calm && dpc < self.thresholds.release_dpc {
            Some(Fluidity::Calm)
        } else {
            None
        }
    }
}

/// Actuador de energía que el gobernador usa para overlay y brillo.
///
/// El replay y las pruebas usan [`DryRunActuator`]; el daemon usa `LiveActuator`.
/// Grabar las llamadas forma parte del contrato: el corpus las compara campo a campo.
pub trait PowerActuator: Send {
    /// Aplica un overlay de energía.
    fn set_overlay(&mut self, profile: PowerProfile);
    /// Aplica un brillo al panel.
    fn set_brightness(&mut self, percent: i32);
    /// Overlay real vigente, si se puede leer.
    fn actual_overlay(&self) -> Option<PowerProfile>;
    /// Último brillo conocido.
    fn brightness(&self) -> i32;
    /// Llamadas registradas, en orden.
    fn calls(&self) -> &[String];

    /// Llamadas registradas desde `index`, para aislar un tick.
    fn calls_since(&self, index: usize) -> Vec<String> {
        self.calls().get(index..).unwrap_or(&[]).to_vec()
    }
}

/// Actuador de pruebas: registra lo que haría y no toca el sistema.
///
/// Estado inicial idéntico al oráculo: overlay Eco, brillo 50. Las llamadas se
/// registran en orden como `overlay:<guid>` y `brightness:<n>`.
#[derive(Clone, Debug)]
pub struct DryRunActuator {
    calls: Vec<String>,
    actual_overlay: &'static str,
    brightness: i32,
}

impl Default for DryRunActuator {
    fn default() -> Self {
        Self::new()
    }
}

impl DryRunActuator {
    /// Actuador en estado inicial del oráculo.
    #[must_use]
    pub fn new() -> Self {
        Self {
            calls: Vec::new(),
            actual_overlay: overlay_guids::ECO,
            brightness: 50,
        }
    }

    /// Llamadas registradas, en orden.
    #[must_use]
    pub fn calls(&self) -> &[String] {
        &self.calls
    }

    /// Llamadas registradas desde el índice dado (para aislar un tick).
    #[must_use]
    pub fn calls_since(&self, index: usize) -> Vec<String> {
        self.calls.get(index..).unwrap_or(&[]).to_vec()
    }

    /// Aplica un overlay y lo registra.
    pub fn set_overlay(&mut self, profile: PowerProfile) {
        let guid = match profile {
            PowerProfile::Performance => overlay_guids::PERFORMANCE,
            PowerProfile::Balanced => overlay_guids::BALANCED,
            PowerProfile::Eco => overlay_guids::ECO,
        };
        self.calls.push(format!("overlay:{guid}"));
        self.actual_overlay = guid;
    }

    /// Aplica un brillo y lo registra.
    pub fn set_brightness(&mut self, percent: i32) {
        self.calls.push(format!("brightness:{percent}"));
        self.brightness = percent;
    }

    /// Overlay actual según el estado simulado.
    #[must_use]
    pub fn actual_overlay(&self) -> Option<PowerProfile> {
        match self.actual_overlay {
            overlay_guids::PERFORMANCE => Some(PowerProfile::Performance),
            overlay_guids::ECO => Some(PowerProfile::Eco),
            overlay_guids::BALANCED => Some(PowerProfile::Balanced),
            _ => None,
        }
    }

    /// Brillo actual según el estado simulado.
    #[must_use]
    pub fn brightness(&self) -> i32 {
        self.brightness
    }
}

impl PowerActuator for DryRunActuator {
    fn set_overlay(&mut self, profile: PowerProfile) {
        DryRunActuator::set_overlay(self, profile);
    }

    fn set_brightness(&mut self, percent: i32) {
        DryRunActuator::set_brightness(self, percent);
    }

    fn actual_overlay(&self) -> Option<PowerProfile> {
        DryRunActuator::actual_overlay(self)
    }

    fn brightness(&self) -> i32 {
        DryRunActuator::brightness(self)
    }

    fn calls(&self) -> &[String] {
        DryRunActuator::calls(self)
    }
}

/// Juegos conocidos por nombre de proceso, en minusculas y sin extension.
///
/// Cubre los juegos que viven fuera de las carpetas de una tienda (Roblox en
/// `AppData`, por ejemplo) y sirve de respaldo si la ruta del ejecutable no se
/// puede leer (anticheat). Los juegos de Steam, Epic, Xbox, GOG, EA, Ubisoft,
/// Riot, Rockstar y `HoYoPlay` entran por ruta sin estar en esta lista.
const GAME_PROCESSES: [&str; 18] = [
    "robloxplayerbeta",
    "bloodstrike",
    "cs2",
    "valorant-win64-shipping",
    "fortniteclient-win64-shipping",
    "r5apex",
    "r5apex_dx12",
    "dota2",
    "gta5",
    "gta5_enhanced",
    "genshinimpact",
    "wutheringwaves",
    "minecraft.windows",
    "leagueclientux",
    "overwatch",
    "wow",
    "destiny2",
    "tslgame",
];

/// Raices de instalacion que delatan un juego por la ruta del ejecutable.
///
/// En minusculas y con separador de Windows. La ruta de Steam no depende de la
/// biblioteca: cualquier disco usa la carpeta steamapps/common, asi que todos
/// los juegos de Steam entran sin mantener una lista por titulo.
const GAME_INSTALL_ROOTS: [&str; 12] = [
    "\\steamapps\\common\\",
    "\\xboxgames\\",
    "\\gog games\\",
    "\\gog galaxy\\games\\",
    "\\epic games\\",
    "\\ea games\\",
    "\\origin games\\",
    "\\ubisoft game launcher\\games\\",
    "\\riot games\\",
    "\\rockstar games\\",
    "\\hoyoplay\\games\\",
    "\\call of duty\\",
];

/// Lanzadores y clientes que comparten raiz con los juegos pero no lo son.
const LAUNCHER_PATHS: [&str; 5] = [
    "\\epic games\\launcher\\",
    "\\riot games\\riot client\\",
    "\\rockstar games\\launcher\\",
    "\\gog galaxy\\galaxyclient",
    "\\ubisoft game launcher\\ubisoftconnect",
];

/// Verdadero si la ruta del ejecutable esta dentro de una instalacion de juego.
///
/// Puro y sin acceso al disco: la decision del gobernador sigue siendo
/// determinista y rejugable desde el corpus.
fn is_game_install_path(path: &str) -> bool {
    let lower = path.replace('/', "\\").to_ascii_lowercase();
    if LAUNCHER_PATHS
        .iter()
        .any(|excluded| lower.contains(excluded))
    {
        return false;
    }
    GAME_INSTALL_ROOTS.iter().any(|root| lower.contains(root))
}

/// El gobernador: máquina de estados que decide el perfil de energía en cada tick.
///
/// Port de `Governor.cs`. Determinista: misma configuración, misma secuencia de
/// sensores y mismo reloj producen la misma secuencia de decisiones.
pub struct Governor<A: PowerActuator = DryRunActuator> {
    config: Config,
    mode: Mode,
    actuator: A,
    guard: FluidityGuard,

    current_profile: PowerProfile,
    last_reason: String,
    force_apply: bool,
    has_applied: bool,
    last_change: i128,

    demand_hot_since: Option<i128>,
    demand_until: Option<i128>,

    thermal_high_since: Option<i128>,
    thermal_latched: bool,

    next_reconcile: Option<i128>,
    drift_since: Option<i128>,

    last_applied_brightness: Option<i32>,
    last_brightness_change: i128,
    brightness_manual_until: Option<i128>,
    /// Suelo de brillo adoptado tras una bajada manual: nunca se sube por encima.
    brightness_manual_floor: Option<i32>,
    /// Modo en el que se adoptó el suelo; al cambiar de modo, muere.
    brightness_floor_mode: Option<Mode>,

    last_fluidity_level: Fluidity,
    last_decision: Decision,
}

impl Governor<DryRunActuator> {
    /// Crea un gobernador con la configuración del corpus y el actuador `DryRun`.
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self::with_actuator(config, DryRunActuator::new())
    }
}

impl<A: PowerActuator> Governor<A> {
    /// Crea un gobernador con el actuador dado.
    #[must_use]
    pub fn with_actuator(config: Config, actuator: A) -> Self {
        Self {
            mode: Mode::Auto,
            actuator,
            guard: FluidityGuard::with_config(&config),
            config,
            current_profile: PowerProfile::Eco,
            last_reason: "inicio".to_string(),
            force_apply: true,
            has_applied: false,
            last_change: i128::MIN,
            demand_hot_since: None,
            demand_until: None,
            thermal_high_since: None,
            thermal_latched: false,
            next_reconcile: None,
            drift_since: None,
            last_applied_brightness: None,
            last_brightness_change: i128::MIN,
            brightness_manual_until: None,
            brightness_manual_floor: None,
            brightness_floor_mode: None,
            last_fluidity_level: Fluidity::Calm,
            last_decision: Decision::initial(),
        }
    }

    /// Modo actual; cambiarlo fuerza aplicar el perfil.
    #[must_use]
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Cambia el modo. Si no cambia, no fuerza nada.
    pub fn set_mode(&mut self, value: Mode) {
        if self.mode != value {
            self.mode = value;
            self.force_apply = true;
        }
    }
    /// Activa o desactiva el trabajo autonomo en caliente (lo recarga el
    /// sampler desde config.json): sin atenuacion por reposo ni hibernacion.
    pub fn set_autonomous_work(&mut self, enabled: bool) {
        self.config.autonomous_work = enabled;
    }

    /// Última decisión publicada.
    #[must_use]
    pub fn last_decision(&self) -> &Decision {
        &self.last_decision
    }

    /// Llamadas registradas por el actuador, en orden.
    #[must_use]
    pub fn actuator_calls(&self) -> &[String] {
        self.actuator.calls()
    }

    /// Un tick completo, como `TickAsync` del oráculo sobre `DryRunActuator`.
    ///
    /// `at_ns` es el instante congelado del reloj en nanosegundos de época
    /// (mismas unidades para toda la secuencia). Devuelve la decisión resultante
    /// y las llamadas al actuador de este tick.
    pub fn tick(&mut self, snapshot: &Sensors, at_ns: i128) -> Decision {
        if self.mode == Mode::Pause {
            self.last_reason = "pausado".to_string();
            let decision = Decision {
                mode: self.mode,
                profile: self.current_profile,
                desired_profile: self.current_profile,
                fluidity: self.guard.level(),
                brightness_target: None,
                brightness_applied: false,
                brightness_manual: self.brightness_is_manual(at_ns),
                eco_qos_enabled: false,
                eco_qos_under_pressure: false,
                boost_wanted: false,
                boost_level: self.boost_level(),
                hibernate_requested: false,
                reason: self.last_reason.clone(),
                actuator_calls: Vec::new(),
            };
            self.last_decision = decision.clone();
            return decision;
        }

        let game = self.game_foreground(snapshot);
        let hibernate = !self.config.autonomous_work
            && !game
            && matches!(
                snapshot.battery_percent,
                b if b >= 0 && b <= self.config.battery_critical_percent
            );

        let level = self
            .guard
            .update(snapshot.cpu_queue_length, snapshot.dpc_percent, at_ns);
        self.last_fluidity_level = level;

        let desired = self.resolve_desired(snapshot, at_ns);
        let demand_active = matches!(self.demand_until, Some(until) if at_ns < until);
        let may_change = at_ns.saturating_sub(self.last_change)
            >= MIN_PROFILE_INTERVAL_MS * MS_TO_NS
            || demand_active;

        let calls_before = self.actuator.calls().len();

        if self.force_apply || !self.has_applied || (desired != self.current_profile && may_change)
        {
            self.actuator.set_overlay(desired);
            self.current_profile = desired;
            self.last_change = at_ns;
            self.has_applied = true;
            self.force_apply = false;
            self.last_reason = Self::reason_text(self.mode, snapshot.source, desired);
        } else if desired != self.current_profile {
            self.last_reason = "histéresis".to_string();
        }

        let brightness = self.update_brightness(snapshot, at_ns);
        self.reconcile(desired, at_ns);

        let eco_wanted = self.config.enable_eco_qos
            && snapshot.source == Some(Source::Battery)
            && desired != PowerProfile::Performance
            && self.mode != Mode::Performance
            && !game;
        let under_pressure = level != Fluidity::Calm;
        let (boost_wanted, boost_level) = self.resolve_boost(snapshot);

        let calls = self.actuator.calls_since(calls_before);

        let decision = Decision {
            mode: self.mode,
            profile: self.current_profile,
            desired_profile: desired,
            fluidity: level,
            brightness_target: brightness.target,
            brightness_applied: brightness.applied,
            brightness_manual: brightness.manual,
            eco_qos_enabled: eco_wanted,
            eco_qos_under_pressure: under_pressure,
            boost_wanted,
            boost_level,
            hibernate_requested: hibernate,
            reason: self.last_reason.clone(),
            actuator_calls: calls,
        };
        self.last_decision = decision.clone();
        decision
    }

    /// Motivo exacto: `"{Mode} · {Source} → {Profile}"`.
    fn reason_text(mode: Mode, source: Option<Source>, profile: PowerProfile) -> String {
        let source_str = match source {
            Some(Source::Ac) => "Ac",
            Some(Source::Battery) => "Battery",
            None => "Unknown",
        };
        format!("{} · {} → {}", mode.as_str(), source_str, profile.as_str())
    }

    /// Nivel configurado para el primer plano.
    fn boost_level(&self) -> BoostLevel {
        if self.config.foreground_boost == "high" {
            BoostLevel::High
        } else {
            BoostLevel::AboveNormal
        }
    }

    /// Verdadero si el primer plano es un juego y el modo juego esta activo.
    ///
    /// Dos vias: la lista explicita (juegos fuera de tiendas o con ruta
    /// ilegible por anticheat) y la ruta bajo una carpeta de juegos conocida
    /// (cualquier titulo de Steam, Epic, Xbox, GOG, EA, Ubisoft, Riot,
    /// Rockstar o `HoYoPlay`).
    fn game_foreground(&self, snapshot: &Sensors) -> bool {
        if !self.config.game_mode {
            return false;
        }
        let name = snapshot.foreground_exe.as_deref().map(|exe| {
            exe.rsplit(['\\', '/'])
                .next()
                .unwrap_or(exe)
                .trim_end_matches(".exe")
                .to_ascii_lowercase()
        });
        if name
            .as_deref()
            .is_some_and(|name| GAME_PROCESSES.contains(&name))
        {
            return true;
        }
        snapshot
            .foreground_path
            .as_deref()
            .is_some_and(is_game_install_path)
    }

    /// Cálculo puro de si el primer plano pide prioridad.
    ///
    /// Con un juego delante se pide `High` siempre y no se depende de
    /// `user_active`: ese sensor parpadea y provocaba subidas y bajadas de
    /// prioridad cada pocos segundos, justo lo que un juego no quiere.
    fn resolve_boost(&self, snapshot: &Sensors) -> (bool, BoostLevel) {
        let can_boost =
            snapshot.foreground_pid > 0 && matches!(self.mode, Mode::Auto | Mode::Performance);
        if self.game_foreground(snapshot) {
            return (can_boost, BoostLevel::High);
        }
        let wanted = self.config.foreground_boost != "off"
            && snapshot.source == Some(Source::Ac)
            && snapshot.user_active
            && can_boost;
        (wanted, self.boost_level())
    }

    /// Resuelve el perfil deseado, como `ResolveDesired` del oráculo.
    fn resolve_desired(&mut self, snapshot: &Sensors, now: i128) -> PowerProfile {
        if self.mode == Mode::Performance {
            return PowerProfile::Performance;
        }
        if self.mode == Mode::Eco {
            return PowerProfile::Eco;
        }

        let thermal = self.thermal_breached(snapshot, now);

        if snapshot.source == Some(Source::Ac) {
            return if thermal {
                PowerProfile::Balanced
            } else {
                PowerProfile::Performance
            };
        }

        let allow = matches!(
            snapshot.battery_percent,
            b if b < 0 || b > self.config.battery_eco_percent
        );
        self.update_demand(snapshot, now, allow);

        if thermal {
            return PowerProfile::Balanced;
        }
        if matches!(self.demand_until, Some(until) if now < until) {
            return PowerProfile::Performance;
        }
        PowerProfile::Eco
    }

    /// Sigue la demanda en vez de disparar ráfagas con temporizador.
    fn update_demand(&mut self, snapshot: &Sensors, now: i128, allow: bool) {
        if !allow {
            self.demand_until = None;
            self.demand_hot_since = None;
            return;
        }

        let hot = snapshot.foreground_cpu_percent
            >= f64::from(self.config.demand_enter_foreground_cpu_percent)
            || (snapshot.user_active
                && snapshot.cpu_total_percent
                    >= f64::from(self.config.demand_enter_total_cpu_percent));

        if !hot {
            self.demand_hot_since = None;
            return;
        }

        let since = *self.demand_hot_since.get_or_insert(now);
        let active = matches!(self.demand_until, Some(until) if now < until);

        if active || now.saturating_sub(since) >= self.config.demand_enter_after_ms * MS_TO_NS {
            self.demand_until =
                Some(now.saturating_add(self.config.demand_release_after_ms * MS_TO_NS));
        }
    }

    /// Detecta si el umbral térmico se ha sobrepasado y queda fijado.
    fn thermal_breached(&mut self, snapshot: &Sensors, now: i128) -> bool {
        let over_temperature = matches!(
            snapshot.temperature_c,
            Some(c) if c >= self.config.thermal_throttle_c
        );
        let throttle = snapshot.throttle_known
            && matches!(snapshot.throttle_reasons, Some(r) if r & 0x09 != 0);

        if over_temperature || throttle {
            let since = *self.thermal_high_since.get_or_insert(now);
            if now.saturating_sub(since) >= THERMAL_RAMP_MS * MS_TO_NS {
                self.thermal_latched = true;
            }
        } else if !matches!(
            snapshot.temperature_c,
            Some(r) if r > self.config.thermal_recover_c
        ) {
            self.thermal_high_since = None;
            self.thermal_latched = false;
        }

        self.thermal_latched
    }

    /// Ajusta el brillo según el modo, la fuente y la inactividad.
    ///
    /// Regla de brillo manual (producto, 2026-12-13): bajar el brillo a mano
    /// nunca se revierte subiendo — bajar ahorra batería y es lo que el
    /// usuario pidió, así que se adopta como suelo hasta que cambie el modo.
    /// Subirlo por encima del objetivo configurado se tolera durante la
    /// gracia de cesión y después vuelve al objetivo.
    fn update_brightness(&mut self, snapshot: &Sensors, now: i128) -> BrightnessOutcome {
        let current = snapshot.brightness_percent;

        let mut target = match self.mode {
            Mode::Performance => self.config.ac_brightness,
            Mode::Eco => self.config.dc_brightness,
            _ => {
                if snapshot.source == Some(Source::Ac) {
                    self.config.ac_brightness
                } else {
                    self.config.dc_brightness
                }
            }
        };

        if snapshot.source == Some(Source::Battery)
            && !self.config.autonomous_work
            && !self.game_foreground(snapshot)
            && snapshot.idle_seconds * 1000.0 >= self.config.idle_dim_after_ms as f64
            && self.mode != Mode::Performance
        {
            target = target.min(self.config.idle_dim_brightness);
        }

        // El suelo manual muere al cambiar de modo: la elección explícita
        // del usuario (p. ej. Rendimiento) manda sobre el suelo anterior.
        if self.brightness_floor_mode != Some(self.mode) {
            self.brightness_manual_floor = None;
            self.brightness_floor_mode = None;
        }

        if let Some(until) = self.brightness_manual_until {
            if now >= until {
                self.brightness_manual_until = None;
                if current >= 0 {
                    self.last_applied_brightness = Some(current);
                }
            }
        }

        let drift = matches!(
            self.last_applied_brightness,
            Some(applied) if current >= 0 && (current - applied).abs() > 2
        );
        if drift && now.saturating_sub(self.last_brightness_change) > 8_000 * MS_TO_NS {
            self.last_applied_brightness = Some(current);
            self.last_brightness_change = now;
            if current < target {
                self.brightness_manual_floor = Some(current);
                self.brightness_floor_mode = Some(self.mode);
                self.brightness_manual_until = None;
            } else {
                self.brightness_manual_floor = None;
                self.brightness_floor_mode = None;
                self.brightness_manual_until = Some(now.saturating_add(30 * 60_000 * MS_TO_NS));
            }
            return BrightnessOutcome {
                target: None,
                applied: false,
                manual: true,
            };
        }

        if self.brightness_is_manual(now) {
            return BrightnessOutcome {
                target: None,
                applied: false,
                manual: true,
            };
        }

        if let Some(floor) = self.brightness_manual_floor {
            target = target.min(floor);
        }
        let manual = self.brightness_manual_floor.is_some();

        if self.last_applied_brightness == Some(target) {
            self.last_applied_brightness = Some(target);
            return BrightnessOutcome {
                target: Some(target),
                applied: false,
                manual,
            };
        }

        self.actuator.set_brightness(target);
        self.last_applied_brightness = Some(target);
        self.last_brightness_change = now;

        BrightnessOutcome {
            target: Some(target),
            applied: true,
            manual,
        }
    }

    /// Reajusta el overlay si se detecta un desvío sostenido.
    fn reconcile(&mut self, desired: PowerProfile, now: i128) {
        if let Some(since) = self.drift_since {
            if now.saturating_sub(since) >= self.config.drift_grace_ms * MS_TO_NS {
                self.actuator.set_overlay(desired);
                self.drift_since = None;
                self.next_reconcile =
                    Some(now.saturating_add(self.config.reconcile_every_ms * MS_TO_NS));
                return;
            }
        }

        if let Some(next) = self.next_reconcile {
            if now < next {
                return;
            }
        }
        self.next_reconcile = Some(now.saturating_add(self.config.reconcile_every_ms * MS_TO_NS));

        let actual = self.actuator.actual_overlay();
        if actual.is_none() || actual == Some(desired) {
            self.drift_since = None;
            return;
        }
        self.drift_since = Some(now);
    }

    fn brightness_is_manual(&self, now: i128) -> bool {
        matches!(self.brightness_manual_until, Some(until) if now < until)
    }
}

#[cfg(test)]
impl Governor<DryRunActuator> {
    /// Solo para pruebas: simula que otro programa cambió el overlay por fuera.
    pub(crate) fn actuator_mut(&mut self) -> &mut DryRunActuator {
        &mut self.actuator
    }
}

/// Resultado del brillo en un tick: objetivo, si se aplicó y si Aura cedió el control.
struct BrightnessOutcome {
    target: Option<i32>,
    applied: bool,
    manual: bool,
}

/// Intervalo mínimo entre cambios de perfil, como el oráculo, en milisegundos.
const MIN_PROFILE_INTERVAL_MS: i128 = 5_000;
/// Rampa térmica antes de fijar el modo equilibrado, en milisegundos.
const THERMAL_RAMP_MS: i128 = 5_000;
/// Factor de conversión ms → ns.
const MS_TO_NS: i128 = 1_000_000;
/// Cadencia de muestreo del sampler, en milisegundos.
pub const SAMPLER_INTERVAL_MS: u64 = 2_000;

/// Utilidades de prueba: sensores y configuración mínimos y deterministas.
#[cfg(test)]
mod tests {
    use super::{
        BoostLevel, Decision, Fluidity, Governor, Mode, PowerProfile, is_game_install_path,
    };
    use crate::corpus::Config;
    use crate::snapshot::{Sensors, Source};

    /// Sensores neutros: AC, sin presión, brillo sin dato, nada de CPU.
    fn base_sensors() -> Sensors {
        Sensors {
            source: Some(Source::Ac),
            battery_percent: 100,
            cpu_total_percent: 0.0,
            foreground_cpu_percent: 0.0,
            foreground_pid: 1,
            user_active: true,
            idle_seconds: 0.0,
            brightness_percent: -1,
            temperature_c: None,
            throttle_reasons: None,
            throttle_known: false,
            cpu_queue_length: None,
            dpc_percent: None,
            process_count: Some(100),
            ..Sensors::default()
        }
    }

    /// Un tick con sensores neutros a un instante dado.
    fn one_tick(config: Config) -> Decision {
        let mut gov = Governor::new(config);
        gov.tick(&base_sensors(), 100)
    }

    #[test]
    fn initial_state_is_eco_and_first_tick_applies_performance() {
        let d = one_tick(Config::default());
        assert_eq!(d.profile, PowerProfile::Performance);
        assert_eq!(d.desired_profile, PowerProfile::Performance);
        // AC, sin calor: el oráculo elige rendimiento.
        assert_eq!(d.fluidity, Fluidity::Calm);
        assert_eq!(d.reason, "Auto · Ac → Performance");
        // Dos llamadas: overlay y brillo (brillo sin dato no fuerza manual).
        assert_eq!(d.actuator_calls.len(), 2);
    }

    #[test]
    fn battery_source_picks_eco_when_low() {
        let config = Config {
            battery_eco_percent: 25,
            ..Default::default()
        };
        let mut gov = Governor::new(config.clone());
        let mut s = base_sensors();
        s.source = Some(Source::Battery);
        s.battery_percent = 10;
        // batería por debajo del umbral eco → Eco.
        let d = gov.tick(&s, 100);
        assert_eq!(d.profile, PowerProfile::Eco);
    }

    #[test]
    fn hibernate_when_battery_critical() {
        let config = Config {
            battery_critical_percent: 5,
            ..Default::default()
        };
        let mut gov = Governor::new(config);
        let mut s = base_sensors();
        s.source = Some(Source::Battery);
        s.battery_percent = 3;
        let d = gov.tick(&s, 100);
        assert!(d.hibernate_requested);
    }

    #[test]
    fn fail_open_guard_keeps_calm_when_no_sensor() {
        let mut guard = crate::engine::governor::FluidityGuard::default();
        // Sin dato de cola ni DPC: nunca escala, siempre Calm.
        for i in 0..5 {
            let level = guard.update(None, None, i * 1_000_000_000);
            assert_eq!(level, Fluidity::Calm);
        }
        assert_eq!(guard.level(), Fluidity::Calm);
    }

    #[test]
    fn guard_enter_dwell_holds_until_sustained() {
        let config = Config {
            pressure_enter_dwell_ms: 3_000,
            ..Default::default()
        };
        let mut guard = crate::engine::governor::FluidityGuard::with_config(&config);
        // Presión crítica (cola >= 8) pero solo 1 s de duración: no debe escalar aún.
        let level = guard.update(Some(90.0), Some(0.0), 1_000_000_000);
        assert_eq!(level, Fluidity::Calm);
        // Pasa el umbral de 3 s sostenidos: ahora sí escala a Critical.
        let level = guard.update(Some(90.0), Some(0.0), 4_000_000_000);
        assert_eq!(level, Fluidity::Critical);
    }

    #[test]
    fn guard_release_dwell_requires_sustained_calm() {
        let config = Config {
            pressure_enter_dwell_ms: 0,
            ..Default::default()
        };
        let mut guard = crate::engine::governor::FluidityGuard::with_config(&config);
        // Entra a Critical de inmediato (dwell de entrada 0).
        assert_eq!(guard.update(Some(90.0), Some(0.0), 0), Fluidity::Critical);
        // Suavizado por debajo de la banda de liberación: no baja de inmediato.
        // La calma se ancla a 5 s; a 10 s han pasado solo 5 s (< 15 s).
        let still = guard.update(Some(0.0), Some(0.0), 5_000_000_000);
        assert_eq!(still, Fluidity::Critical);
        let still2 = guard.update(Some(0.0), Some(0.0), 10_000_000_000);
        assert_eq!(still2, Fluidity::Critical);
        // Pasa 15 s de calma sostenida desde 5 s (t=20 s): libera a Calm.
        let released = guard.update(Some(0.0), Some(0.0), 20_000_000_000);
        assert_eq!(released, Fluidity::Calm);
    }

    #[test]
    fn guard_release_band_between_calm_and_elevated() {
        // Entre "normalizado" (< release) y el umbral de entrada no cambia nada:
        // la cola cae a 3 (>= release 2.0 pero < elevated 4.0) con DPC bajo → histeresis.
        let config = Config {
            pressure_enter_dwell_ms: 0,
            ..Default::default()
        };
        let mut guard = crate::engine::governor::FluidityGuard::with_config(&config);
        // Subir a Elevated con cola 5 (>= 4.0 elevado).
        assert_eq!(guard.update(Some(5.0), Some(0.0), 0), Fluidity::Elevated);
        // Caer a 3: instantáneo Calm pero cola >= release (2.0) → banda, se mantiene.
        let held = guard.update(Some(3.0), Some(0.0), 1_000_000_000);
        assert_eq!(held, Fluidity::Elevated);
    }

    #[test]
    fn idle_dimming_lowers_brightness_on_battery() {
        let config = Config {
            dc_brightness: 55,
            idle_dim_brightness: 30,
            idle_dim_after_ms: 120_000,
            ..Default::default()
        };
        let mut gov = Governor::new(config.clone());
        let mut s = base_sensors();
        s.source = Some(Source::Battery);
        s.battery_percent = 80;
        s.idle_seconds = 300.0;
        s.brightness_percent = -1;
        let d = gov.tick(&s, 100);
        // Inactivo mucho tiempo en batería: brillo acotado al de reposo.
        assert_eq!(d.brightness_target, Some(30));
    }

    #[test]
    fn ac_brightness_not_dimmed_when_idle() {
        let config = Config {
            ac_brightness: 90,
            ..Default::default()
        };
        let mut gov = Governor::new(config.clone());
        let mut s = base_sensors();
        s.source = Some(Source::Ac);
        s.idle_seconds = 300.0;
        s.brightness_percent = -1;
        let d = gov.tick(&s, 100);
        // En AC el brillo de reposo no se aplica: queda el de AC.
        assert_eq!(d.brightness_target, Some(90));
    }

    #[test]
    fn autonomous_work_skips_idle_dim_and_hibernate() {
        let config = Config {
            autonomous_work: true,
            dc_brightness: 55,
            idle_dim_brightness: 30,
            idle_dim_after_ms: 120_000,
            battery_critical_percent: 5,
            ..Default::default()
        };
        let mut gov = Governor::new(config);
        let mut s = base_sensors();
        s.source = Some(Source::Battery);
        s.battery_percent = 3;
        s.idle_seconds = 300.0;
        s.brightness_percent = -1;
        let d = gov.tick(&s, 100);
        assert!(!d.hibernate_requested);
        assert_eq!(d.brightness_target, Some(55));
    }

    #[test]
    fn game_foreground_gets_high_priority_even_without_user_input() {
        let config = Config {
            game_mode: true,
            ..Default::default()
        };
        let mut gov = Governor::new(config);
        let mut s = base_sensors();
        s.source = Some(Source::Battery);
        s.user_active = false;
        s.foreground_exe = Some("RobloxPlayerBeta".to_string());
        s.foreground_pid = 9776;
        let d = gov.tick(&s, 100);
        assert!(d.boost_wanted, "el juego siempre pide prioridad");
        assert_eq!(d.boost_level, BoostLevel::High);
    }

    #[test]
    fn apex_dx12_and_bloodstrike_paths_are_games() {
        for path in [
            r"C:\Program Files (x86)\Steam\steamapps\common\Apex Legends\r5apex_dx12.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\BLOODSTRIKE\Engine\Binaries\Win64\BloodStrike.exe",
            r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe",
        ] {
            let mut s = base_sensors();
            s.source = Some(Source::Battery);
            s.user_active = false;
            s.foreground_exe = Some("juego sin listar".to_string());
            s.foreground_path = Some(path.to_string());
            s.foreground_pid = 6876;
            let config = Config {
                game_mode: true,
                ..Default::default()
            };
            let mut gov = Governor::new(config);
            let d = gov.tick(&s, 100);
            assert!(d.boost_wanted, "juego detectado por ruta: {path}");
            assert_eq!(d.boost_level, BoostLevel::High);
        }
    }

    #[test]
    fn any_steam_game_is_a_game_even_without_its_name() {
        let mut s = base_sensors();
        s.foreground_exe = Some("UnknownGame".to_string());
        s.foreground_path =
            Some(r"F:\Juegos\SteamLibrary\steamapps\common\Algo\bin\game.exe".to_string());
        s.foreground_pid = 500;
        let config = Config {
            game_mode: true,
            ..Default::default()
        };
        let gov = Governor::new(config);
        assert!(gov.game_foreground(&s));
        let off = Config {
            game_mode: false,
            ..Default::default()
        };
        let gov_off = Governor::new(off);
        assert!(!gov_off.game_foreground(&s));
    }

    #[test]
    fn other_game_stores_are_detected_by_path() {
        for path in [
            r"C:\Program Files\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe",
            r"C:\XboxGames\Forza Horizon 5\Content\ForzaHorizon5.exe",
            r"C:\GOG Games\Disco Elysium\disco.exe",
            r"C:\Program Files\EA Games\Battlefield 2042\bf2042.exe",
            r"C:\Program Files (x86)\Ubisoft Game Launcher\games\Far Cry 6\bin\FarCry6.exe",
            r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe",
            r"C:\Program Files\Rockstar Games\Grand Theft Auto V\GTA5.exe",
            r"C:\Program Files\HoYoPlay\games\Genshin Impact Game\GenshinImpact.exe",
        ] {
            assert!(is_game_install_path(path), "deberia ser juego: {path}");
        }
    }

    #[test]
    fn launchers_and_normal_apps_are_not_games() {
        for path in [
            r"C:\Program Files (x86)\Steam\bin\steamwebhelper.exe",
            r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win32\EpicGamesLauncher.exe",
            r"C:\Program Files\GOG Galaxy\GalaxyClient.exe",
            r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\UbisoftConnect.exe",
            r"C:\Program Files\Riot Games\Riot Client\RiotClientServices.exe",
            r"C:\Program Files\Rockstar Games\Launcher\Launcher.exe",
            r"C:\Windows\explorer.exe",
            r"C:\Users\Admin\AppData\Local\Programs\opencode\opencode.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        ] {
            assert!(!is_game_install_path(path), "no deberia ser juego: {path}");
        }
    }

    #[test]
    fn a_listed_game_still_matches_when_the_path_is_unreadable() {
        let mut s = base_sensors();
        s.foreground_exe = Some("BloodStrike.exe".to_string());
        s.foreground_path = None;
        s.foreground_pid = 6880;
        let config = Config {
            game_mode: true,
            ..Default::default()
        };
        let mut gov = Governor::new(config);
        let d = gov.tick(&s, 100);
        assert!(d.boost_wanted);
        assert_eq!(d.boost_level, BoostLevel::High);
    }

    #[test]
    fn game_mode_off_restores_the_old_rules() {
        let config = Config {
            game_mode: false,
            ..Default::default()
        };
        let mut gov = Governor::new(config);
        let mut s = base_sensors();
        s.source = Some(Source::Battery);
        s.user_active = false;
        s.foreground_exe = Some("RobloxPlayerBeta".to_string());
        s.foreground_pid = 9776;
        let d = gov.tick(&s, 100);
        assert!(!d.boost_wanted);
    }

    #[test]
    fn game_foreground_skips_idle_dim_hibernate_and_eco_qos() {
        let config = Config {
            game_mode: true,
            dc_brightness: 55,
            idle_dim_brightness: 30,
            idle_dim_after_ms: 120_000,
            battery_critical_percent: 5,
            ..Default::default()
        };
        let mut gov = Governor::new(config);
        let mut s = base_sensors();
        s.source = Some(Source::Battery);
        s.battery_percent = 3;
        s.idle_seconds = 300.0;
        s.brightness_percent = -1;
        s.foreground_exe = Some("robloxplayerbeta.exe".to_string());
        s.foreground_pid = 9776;
        let d = gov.tick(&s, 100);
        assert!(!d.hibernate_requested);
        assert_eq!(d.brightness_target, Some(55));
        assert!(!d.eco_qos_enabled, "sin EcoQoS con un juego delante");
    }

    fn battery_config() -> Config {
        Config {
            ac_brightness: 90,
            dc_brightness: 55,
            ..Default::default()
        }
    }

    fn battery_sensors(brightness: i32) -> Sensors {
        let mut s = base_sensors();
        s.source = Some(Source::Battery);
        s.battery_percent = 80;
        s.brightness_percent = brightness;
        s
    }

    fn brightness_calls(d: &Decision) -> Vec<&str> {
        d.actuator_calls
            .iter()
            .map(String::as_str)
            .filter(|c| c.starts_with("brightness:"))
            .collect()
    }

    #[test]
    fn manual_lower_is_never_raised_back() {
        const S: i128 = 1_000_000_000;
        let mut gov = Governor::new(battery_config());
        let d0 = gov.tick(&battery_sensors(55), 0);
        assert_eq!(brightness_calls(&d0), vec!["brightness:55"]);
        // El usuario baja a 30 (oscuridad): se adopta y no se aplica nada.
        let d1 = gov.tick(&battery_sensors(30), 10 * S);
        assert!(d1.brightness_manual && !d1.brightness_applied);
        assert!(brightness_calls(&d1).is_empty());
        // Muy pasado el antiguo plazo de cesión (30 min): sigue sin subir.
        let d2 = gov.tick(&battery_sensors(30), (10 + 31 * 60) * S);
        assert_eq!(d2.brightness_target, Some(30));
        assert!(d2.brightness_manual && !d2.brightness_applied);
        assert!(brightness_calls(&d2).is_empty());
        let d3 = gov.tick(&battery_sensors(30), 3 * 3600 * S);
        assert_eq!(d3.brightness_target, Some(30));
        assert!(brightness_calls(&d3).is_empty());
    }

    #[test]
    fn manual_lower_then_raise_still_below_target_updates_floor() {
        const S: i128 = 1_000_000_000;
        let mut gov = Governor::new(battery_config());
        gov.tick(&battery_sensors(55), 0);
        gov.tick(&battery_sensors(30), 10 * S);
        // Sube a 40 (aún bajo el objetivo 55): el suelo se mueve a 40.
        let d = gov.tick(&battery_sensors(40), 20 * S);
        assert!(d.brightness_manual && !d.brightness_applied);
        let later = gov.tick(&battery_sensors(40), (20 + 31 * 60) * S);
        assert_eq!(later.brightness_target, Some(40));
        assert!(brightness_calls(&later).is_empty());
    }

    #[test]
    fn manual_raise_above_target_keeps_grace_then_returns() {
        const S: i128 = 1_000_000_000;
        let mut gov = Governor::new(battery_config());
        gov.tick(&battery_sensors(55), 0);
        // Sube a 80: se tolera durante la cesión, sin aplicar.
        let d1 = gov.tick(&battery_sensors(80), 10 * S);
        assert!(d1.brightness_manual && !d1.brightness_applied);
        let d2 = gov.tick(&battery_sensors(80), (10 + 29 * 60) * S);
        assert!(d2.brightness_manual && !d2.brightness_applied);
        assert!(brightness_calls(&d2).is_empty());
        // Pasada la gracia, vuelve al objetivo de batería.
        let d3 = gov.tick(&battery_sensors(80), (10 + 31 * 60) * S);
        assert_eq!(d3.brightness_target, Some(55));
        assert!(d3.brightness_applied);
        assert_eq!(brightness_calls(&d3), vec!["brightness:55"]);
    }

    #[test]
    fn manual_floor_dies_when_mode_changes() {
        const S: i128 = 1_000_000_000;
        let mut gov = Governor::new(battery_config());
        gov.tick(&battery_sensors(55), 0);
        gov.tick(&battery_sensors(30), 10 * S);
        gov.set_mode(Mode::Performance);
        let d = gov.tick(&battery_sensors(30), 20 * S);
        assert_eq!(d.brightness_target, Some(90));
        assert_eq!(brightness_calls(&d), vec!["brightness:90"]);
    }

    #[test]
    fn reconcile_waits_the_configured_interval_before_correcting_drift() {
        let config = Config {
            reconcile_every_ms: 60_000,
            drift_grace_ms: 30_000,
            ..Default::default()
        };
        let mut gov = Governor::new(config);
        let sensors = base_sensors();

        // Primer tick: aplica Performance y fija el próximo reconocimiento a 60 s.
        let first = gov.tick(&sensors, 0);
        assert_eq!(first.profile, PowerProfile::Performance);

        // Otro programa cambia el overlay por fuera del gobernador.
        gov.actuator_mut().set_overlay(PowerProfile::Eco);

        // A los 40 s no toca reconocer todavía (el intervalo es 60 s): el desvío
        // ni siquiera debe haberse visto. Si el intervalo se sumara en
        // milisegundos en vez de nanosegundos, aquí ya se habría detectado.
        let early = gov.tick(&sensors, 40_000_000_000);
        assert_eq!(early.profile, PowerProfile::Performance);

        // A los 75 s sí toca: se detecta el desvío, pero la gracia de 30 s aún no
        // ha pasado, así que no se corrige todavía. Con el intervalo mal escalado,
        // el desvío llevaría 35 s visto y el overlay ya sería Performance.
        let later = gov.tick(&sensors, 75_000_000_000);
        assert_eq!(later.profile, PowerProfile::Performance);
        assert_eq!(gov.actuator_mut().actual_overlay(), Some(PowerProfile::Eco));
    }

    #[test]
    fn determinism_two_runs_same_sequence() {
        let config = Config::default();
        let d1 = one_tick(config.clone());
        let d2 = one_tick(config.clone());
        // Misma configuración y secuencia → misma decisión campo a campo.
        assert_eq!(d1.describe(), d2.describe());
    }

    #[test]
    fn pause_mode_freezes_profile() {
        let config = Config::default();
        let mut gov = Governor::new(config);
        gov.set_mode(crate::corpus::Mode::Pause);
        let mut s = base_sensors();
        s.cpu_queue_length = Some(90.0);
        let d = gov.tick(&s, 100);
        // En pausa no se decide ni se llama al actuador.
        assert!(d.actuator_calls.is_empty());
        assert_eq!(d.reason, "pausado");
    }
}

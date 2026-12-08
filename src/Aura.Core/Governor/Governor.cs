using Aura.Core.Sensors;

namespace Aura.Core.Governance;

/// <summary>Máquina de estados que decide el perfil de energía en cada tick.</summary>
public sealed class Governor
{
    private static readonly TimeSpan MinProfileInterval = TimeSpan.FromSeconds(5);
    private static readonly TimeSpan BurstRamp = TimeSpan.FromSeconds(2);
    private static readonly TimeSpan ThermalRamp = TimeSpan.FromSeconds(5);

    private readonly AuraConfig _config;
    private readonly ISensorSource _sensors;
    private readonly IActuator _actuator;
    private readonly IClock _clock;
    private readonly IJournal _journal;
    private readonly IEcoQosCoordinator _eco;
    private readonly IForegroundBoost? _boost;
    private readonly FluidityGuard _fluidity;

    private AuraMode _mode = AuraMode.Auto;
    private bool _forceApply = true;
    private bool _hasApplied;
    private DateTimeOffset _lastChange = DateTimeOffset.MinValue;

    private DateTimeOffset? _demandHotSince;
    private DateTimeOffset? _demandUntil;

    private DateTimeOffset? _thermalHighSince;
    private bool _thermalLatched;

    private DateTimeOffset? _nextReconcile;
    private DateTimeOffset? _driftSince;

    private int? _lastAppliedBrightness;
    private DateTimeOffset _lastBrightnessChange = DateTimeOffset.MinValue;
    private DateTimeOffset? _brightnessManualUntil;

    private FluidityLevel _lastFluidityLevel = FluidityLevel.Calm;
    private int _boostedPid;

    public Governor(
        AuraConfig config,
        ISensorSource sensors,
        IActuator actuator,
        IClock clock,
        IJournal journal,
        IEcoQosCoordinator eco,
        IForegroundBoost? boost = null)
    {
        config.Validate();
        _config = config;
        _sensors = sensors;
        _actuator = actuator;
        _clock = clock;
        _journal = journal;
        _eco = eco;
        _boost = boost;
        _fluidity = new FluidityGuard(config.ToFluidityThresholds());
    }

    /// <summary>Presión actual del procesador según el FluidityGuard.</summary>
    public FluidityLevel Fluidity => _fluidity.Level;

    public AuraMode Mode
    {
        get => _mode;
        set
        {
            if (_mode == value) return;
            _mode = value;
            _forceApply = true;
        }
    }

    public PowerProfile CurrentProfile { get; private set; } = PowerProfile.Eco;
    public string LastReason { get; private set; } = "inicio";
    public bool BrightnessIsManual => _brightnessManualUntil is not null && _clock.Now < _brightnessManualUntil;
    public int? LastBrightnessApplied => _lastAppliedBrightness;

    /// <summary>
    /// Todo lo que el gobernador decidió en el último tick. Lo consume el corpus de paridad:
    /// sin esto la decisión habría que deducirla de los efectos, que es frágil.
    /// </summary>
    public GovernorDecision LastDecision { get; private set; } = GovernorDecision.Initial;

    public event Action? HibernateRequested;

    public async Task TickAsync(CancellationToken ct)
    {
        var now = _clock.Now;
        var snapshot = _sensors.Read();

        if (Mode == AuraMode.Pause)
        {
            LastReason = "pausado";
            if (_boost is not null)
            {
                _boost.Release();
                if (_boostedPid != 0)
                {
                    _boostedPid = 0;
                    _journal.Write("Prioridad del primer plano restaurada (pausa).");
                }
            }
            await _eco.ReleaseAllAsync(ct).ConfigureAwait(false);

            LastDecision = new GovernorDecision(
                Mode,
                CurrentProfile,
                CurrentProfile,
                _fluidity.Level,
                null,
                false,
                BrightnessIsManual,
                new EcoQosDecision(false, false, snapshot.ForegroundPid),
                new BoostDecision(false, BoostLevel()),
                false,
                LastReason);
            return;
        }

        var hibernate = snapshot.BatteryPercent >= 0 && snapshot.BatteryPercent <= _config.BatteryCriticalPercent;
        if (hibernate) HibernateRequested?.Invoke();

        var level = _fluidity.Update(new SensorPressure(snapshot), now);
        if (level != _lastFluidityLevel)
        {
            _lastFluidityLevel = level;
            _journal.Write(level switch
            {
                FluidityLevel.Critical =>
                    $"Fluidez: presión crítica (cola {(snapshot.CpuQueueLength ?? 0):0.0} · DPC {(snapshot.DpcPercent ?? 0):0.0} %); EcoQoS reforzado al fondo.",
                FluidityLevel.Elevated =>
                    $"Fluidez: presión alta (cola {(snapshot.CpuQueueLength ?? 0):0.0} · DPC {(snapshot.DpcPercent ?? 0):0.0} %); EcoQoS reforzado al fondo.",
                _ => "Fluidez: presión normalizada; EcoQoS vuelve a la lista curada."
            });
        }

        var desired = ResolveDesired(snapshot, now);
        var demandActive = _demandUntil is DateTimeOffset demandUntil && now < demandUntil;
        var mayChange = now - _lastChange >= MinProfileInterval || demandActive;

        if (_forceApply || !_hasApplied || (desired != CurrentProfile && mayChange))
        {
            await ApplyProfileAsync(desired, snapshot, now, ct).ConfigureAwait(false);
        }
        else if (desired != CurrentProfile)
        {
            LastReason = "histéresis";
        }

        var brightness = await UpdateBrightnessAsync(snapshot, now, ct).ConfigureAwait(false);
        await ReconcileAsync(desired, now, ct).ConfigureAwait(false);

        var ecoWanted = _config.EnableEcoQos
            && snapshot.Source == PowerSource.Battery
            && desired != PowerProfile.Performance
            && Mode != AuraMode.Performance;
        var underPressure = level != FluidityLevel.Calm;
        var boost = ResolveBoost(snapshot);

        await _eco.SyncAsync(ecoWanted, snapshot.ForegroundPid, underPressure, ct).ConfigureAwait(false);
        UpdateForegroundBoost(snapshot, boost);

        LastDecision = new GovernorDecision(
            Mode,
            CurrentProfile,
            desired,
            level,
            brightness.Target,
            brightness.Applied,
            brightness.Manual,
            new EcoQosDecision(ecoWanted, underPressure, snapshot.ForegroundPid),
            boost,
            hibernate,
            LastReason);
    }

    /// <summary>Nivel configurado para el primer plano; solo se usa si hay algo que elevar.</summary>
    private ForegroundBoostLevel BoostLevel() =>
        _config.ForegroundBoost == "high" ? ForegroundBoostLevel.High : ForegroundBoostLevel.AboveNormal;

    /// <summary>
    /// Calculo puro de la clase de prioridad del primer plano. Vive aparte del actuador para que
    /// el corpus pueda grabar la intencion sin tocar ninguna prioridad del sistema.
    /// </summary>
    private BoostDecision ResolveBoost(in SensorSnapshot snapshot)
    {
        var wanted = _config.ForegroundBoost != "off"
            && snapshot.Source == PowerSource.Ac
            && snapshot.UserActive
            && snapshot.ForegroundPid > 0
            && (Mode == AuraMode.Auto || Mode == AuraMode.Performance);

        return new BoostDecision(wanted, BoostLevel());
    }

    /// <summary>
    /// Eleva la prioridad del proceso con el foco solo cuando el usuario esta delante, en
    /// corriente alterna y en modo automatico o rendimiento. Al soltarlo se restaura su clase
    /// original; nunca se baja la prioridad de nada.
    /// </summary>
    private void UpdateForegroundBoost(in SensorSnapshot snapshot, BoostDecision decision)
    {
        if (_boost is null) return;

        if (!decision.Wanted)
        {
            _boost.Release();
            if (_boostedPid != 0)
            {
                _boostedPid = 0;
                _journal.Write("Prioridad del primer plano restaurada.");
            }
            return;
        }

        if (snapshot.ForegroundPid == _boostedPid) return;

        if (_boost.Hold(snapshot.ForegroundPid, decision.Level))
        {
            _boostedPid = snapshot.ForegroundPid;
            _journal.Write($"Primer plano priorizado ({_config.ForegroundBoost}, PID {snapshot.ForegroundPid}).");
        }
        else if (_boostedPid != 0)
        {
            _boostedPid = 0;
            _journal.Write("Prioridad del primer plano restaurada.");
        }
    }

    /// <summary>Adapta el snapshot a la muestra que consume el guard (evita acoplar dominios).</summary>
    private readonly record struct SensorPressure(SensorSnapshot Snapshot)
    {
        public double? QueueLength => Snapshot.CpuQueueLength;
        public double? DpcPercent => Snapshot.DpcPercent;
        public bool Known => Snapshot.CpuQueueLength is not null || Snapshot.DpcPercent is not null;

        public static implicit operator PressureSample(SensorPressure pressure)
            => new(pressure.QueueLength, pressure.DpcPercent);
    }

    private PowerProfile ResolveDesired(in SensorSnapshot snapshot, DateTimeOffset now)
    {
        if (Mode == AuraMode.Performance) return PowerProfile.Performance;
        if (Mode == AuraMode.Eco) return PowerProfile.Eco;

        var thermal = ThermalBreached(snapshot, now);

        if (snapshot.Source == PowerSource.Ac)
            return thermal ? PowerProfile.Balanced : PowerProfile.Performance;

        UpdateDemand(snapshot, now, allow: snapshot.BatteryPercent < 0 || snapshot.BatteryPercent > _config.BatteryEcoPercent);

        if (thermal) return PowerProfile.Balanced;
        if (_demandUntil is DateTimeOffset until && now < until) return PowerProfile.Performance;
        return PowerProfile.Eco;
    }

    /// <summary>
    /// Sigue la demanda en vez de disparar rafagas con temporizador. Entra cuando la carga se
    /// sostiene (rampa de <see cref="AuraConfig.DemandEnterAfter"/>) y solo suelta tras una
    /// ventana de calma (<see cref="AuraConfig.DemandReleaseAfter"/>). Asi el perfil acompaña el
    /// trabajo real —build, scroll, video— en vez de alternar Eco/Performance cada dos minutos.
    /// </summary>
    private void UpdateDemand(in SensorSnapshot snapshot, DateTimeOffset now, bool allow)
    {
        if (!allow)
        {
            _demandUntil = null;
            _demandHotSince = null;
            return;
        }

        var hot = snapshot.ForegroundCpuPercent >= _config.DemandEnterForegroundCpuPercent
            || (snapshot.UserActive && snapshot.CpuTotalPercent >= _config.DemandEnterTotalCpuPercent);

        if (!hot)
        {
            _demandHotSince = null;
            return;
        }

        _demandHotSince ??= now;
        var active = _demandUntil is DateTimeOffset until && now < until;

        // Entrada: exige demanda sostenida para no reaccionar a un pico de un solo muestreo.
        // Permanencia: con la demanda activa, la ventana se renueva en cada tick; al caer,
        // quedan DemandReleaseAfter segundos de margen antes de volver a Eco.
        if (active || now - _demandHotSince.Value >= _config.DemandEnterAfter)
            _demandUntil = now + _config.DemandReleaseAfter;
    }

    private bool ThermalBreached(in SensorSnapshot snapshot, DateTimeOffset now)
    {
        // Dos fuentes: el motivo de limitacion que publica ACPI (fiable en este equipo) y la
        // temperatura, que solo existe si el firmware expone la zona termica.
        var overTemperature = snapshot.TemperatureC is double celsius && celsius >= _config.ThermalThrottleC;

        if (snapshot.ThermalThrottling || overTemperature)
        {
            _thermalHighSince ??= now;
            if (now - _thermalHighSince >= ThermalRamp) _thermalLatched = true;
        }
        else if (snapshot.TemperatureC is not double reading || reading <= _config.ThermalRecoverC)
        {
            _thermalHighSince = null;
            _thermalLatched = false;
        }

        return _thermalLatched;
    }

    private async Task ApplyProfileAsync(PowerProfile profile, SensorSnapshot snapshot, DateTimeOffset now, CancellationToken ct)
    {
        await _actuator.SetOverlayAsync(profile, ct).ConfigureAwait(false);

        CurrentProfile = profile;
        _lastChange = now;
        _hasApplied = true;
        _forceApply = false;
        LastReason = $"{Mode} · {snapshot.Source} → {profile}";
        _journal.Write($"Overlay {profile} ({LastReason}).");
    }

    /// <summary>Resultado del brillo en un tick: objetivo, si se aplicó y si Aura cedió el control.</summary>
    private readonly record struct BrightnessOutcome(int? Target, bool Applied, bool Manual);

    private async Task<BrightnessOutcome> UpdateBrightnessAsync(SensorSnapshot snapshot, DateTimeOffset now, CancellationToken ct)
    {
        var current = snapshot.BrightnessPercent;

        if (_brightnessManualUntil is DateTimeOffset until && now >= until)
        {
            _brightnessManualUntil = null;
            if (current >= 0) _lastAppliedBrightness = current;
            _journal.Write("Control de brillo devuelto a Aura.");
        }

        if (current >= 0
            && _lastAppliedBrightness is int last
            && Math.Abs(current - last) > 2
            && now - _lastBrightnessChange > TimeSpan.FromSeconds(8)
            && !BrightnessIsManual)
        {
            _brightnessManualUntil = now + TimeSpan.FromMinutes(30);
            _journal.Write($"Brillo manual detectado ({current}%); Aura cede el control 30 min.");
            return new BrightnessOutcome(null, false, true);
        }

        if (BrightnessIsManual) return new BrightnessOutcome(null, false, true);

        var target = Mode switch
        {
            AuraMode.Performance => _config.AcBrightness,
            AuraMode.Eco => _config.DcBrightness,
            _ => snapshot.Source == PowerSource.Ac ? _config.AcBrightness : _config.DcBrightness
        };

        if (snapshot.Source == PowerSource.Battery
            && snapshot.IdleTime >= _config.IdleDimAfter
            && Mode != AuraMode.Performance)
        {
            target = Math.Min(target, _config.IdleDimBrightness);
        }

        if (_lastAppliedBrightness == target) return new BrightnessOutcome(target, false, false);

        await _actuator.SetBrightnessAsync(target, ct).ConfigureAwait(false);
        _lastAppliedBrightness = target;
        _lastBrightnessChange = now;
        _journal.Write($"Brillo a {target}%.");
        return new BrightnessOutcome(target, true, false);
    }

    private async Task ReconcileAsync(PowerProfile desired, DateTimeOffset now, CancellationToken ct)
    {
        if (_driftSince is DateTimeOffset since && now - since >= _config.DriftGrace)
        {
            await _actuator.SetOverlayAsync(desired, ct).ConfigureAwait(false);
            _driftSince = null;
            _nextReconcile = now + _config.ReconcileEvery;
            _journal.Write($"Desvío de overlay corregido a {desired}.");
            return;
        }

        if (_nextReconcile is DateTimeOffset next && now < next) return;
        _nextReconcile = now + _config.ReconcileEvery;

        var actual = await _actuator.GetActualOverlayAsync(ct).ConfigureAwait(false);
        if (actual is null || actual == desired)
        {
            _driftSince = null;
            return;
        }

        _driftSince = now;
        _journal.Write($"Overlay externo detectado: {actual}; esperando gracia antes de corregir.");
    }
}
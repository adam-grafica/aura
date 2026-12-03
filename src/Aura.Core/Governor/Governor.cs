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

    private AuraMode _mode = AuraMode.Auto;
    private bool _forceApply = true;
    private bool _hasApplied;
    private DateTimeOffset _lastChange = DateTimeOffset.MinValue;

    private DateTimeOffset? _foregroundHotSince;
    private DateTimeOffset? _burstUntil;
    private DateTimeOffset? _nextBurstAllowed;
    private bool _burstLatched;

    private DateTimeOffset? _thermalHighSince;
    private bool _thermalLatched;

    private DateTimeOffset? _nextReconcile;
    private DateTimeOffset? _driftSince;

    private int? _lastAppliedBrightness;
    private DateTimeOffset _lastBrightnessChange = DateTimeOffset.MinValue;
    private DateTimeOffset? _brightnessManualUntil;

    public Governor(AuraConfig config, ISensorSource sensors, IActuator actuator, IClock clock, IJournal journal, IEcoQosCoordinator eco)
    {
        config.Validate();
        _config = config;
        _sensors = sensors;
        _actuator = actuator;
        _clock = clock;
        _journal = journal;
        _eco = eco;
    }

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

    public event Action? HibernateRequested;

    public async Task TickAsync(CancellationToken ct)
    {
        var now = _clock.Now;
        var snapshot = _sensors.Read();

        if (Mode == AuraMode.Pause)
        {
            LastReason = "pausado";
            await _eco.ReleaseAllAsync(ct).ConfigureAwait(false);
            return;
        }

        if (snapshot.BatteryPercent >= 0 && snapshot.BatteryPercent <= _config.BatteryCriticalPercent)
            HibernateRequested?.Invoke();

        var desired = ResolveDesired(snapshot, now);
        var burstActive = _burstUntil is DateTimeOffset burstUntil && now < burstUntil;
        var mayChange = now - _lastChange >= MinProfileInterval || burstActive;

        if (_forceApply || !_hasApplied || (desired != CurrentProfile && mayChange))
        {
            await ApplyProfileAsync(desired, snapshot, now, ct).ConfigureAwait(false);
        }
        else if (desired != CurrentProfile)
        {
            LastReason = "histéresis";
        }

        await UpdateBrightnessAsync(snapshot, now, ct).ConfigureAwait(false);
        await ReconcileAsync(desired, now, ct).ConfigureAwait(false);

        var ecoWanted = _config.EnableEcoQos
            && snapshot.Source == PowerSource.Battery
            && desired != PowerProfile.Performance
            && Mode != AuraMode.Performance;

        await _eco.SyncAsync(ecoWanted, snapshot.ForegroundPid, ct).ConfigureAwait(false);
    }

    private PowerProfile ResolveDesired(in SensorSnapshot snapshot, DateTimeOffset now)
    {
        if (Mode == AuraMode.Performance) return PowerProfile.Performance;
        if (Mode == AuraMode.Eco) return PowerProfile.Eco;

        var thermal = ThermalBreached(snapshot, now);

        if (snapshot.Source == PowerSource.Ac)
            return thermal ? PowerProfile.Balanced : PowerProfile.Performance;

        updateBurst(snapshot, now, allow: snapshot.BatteryPercent < 0 || snapshot.BatteryPercent > _config.BatteryEcoPercent);

        if (thermal) return PowerProfile.Balanced;
        if (_burstUntil is DateTimeOffset until && now < until) return PowerProfile.Performance;
        return PowerProfile.Eco;
    }

    private void updateBurst(in SensorSnapshot snapshot, DateTimeOffset now, bool allow)
    {
        var burstRunning = _burstUntil is DateTimeOffset until && now < until;

        // El pestillo solo evita solapar rafagas; al terminar, el enfriamiento manda el ritmo.
        if (!burstRunning) _burstLatched = false;

        var hotThreshold = _config.BurstForegroundCpuPercent;
        var coldThreshold = Math.Max(0, hotThreshold - 10);

        // Histeresis: para empezar a contar hace falta el umbral alto; para dejar de contar,
        // basta bajar 10 puntos. Evita reiniciar la rampa con oscilaciones de un tick.
        var threshold = _foregroundHotSince is null ? hotThreshold : coldThreshold;
        var foregroundHot = snapshot.ForegroundCpuPercent >= threshold;
        var inputBurst = snapshot.UserActive && snapshot.CpuTotalPercent >= _config.BurstTotalCpuPercent;

        if (foregroundHot) _foregroundHotSince ??= now;
        else if (!inputBurst) _foregroundHotSince = null;

        var sustained = _foregroundHotSince is DateTimeOffset since && now - since >= BurstRamp;

        if (!allow)
        {
            _burstUntil = null;
            _burstLatched = false;
            return;
        }

        if (_burstLatched || !(sustained || inputBurst)) return;
        if (_nextBurstAllowed is DateTimeOffset next && now < next) return;

        _burstUntil = now + _config.BurstDuration;
        _nextBurstAllowed = _burstUntil + _config.BurstCooldown;
        _burstLatched = true;
        _journal.Write($"Ráfaga de rendimiento en batería durante {_config.BurstDuration.TotalSeconds:0} s.");
    }

    private bool ThermalBreached(in SensorSnapshot snapshot, DateTimeOffset now)
    {
        if (snapshot.TemperatureC is not double temperature) return _thermalLatched;

        if (temperature >= _config.ThermalThrottleC)
        {
            _thermalHighSince ??= now;
            if (now - _thermalHighSince >= ThermalRamp) _thermalLatched = true;
        }
        else if (temperature <= _config.ThermalRecoverC)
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

    private async Task UpdateBrightnessAsync(SensorSnapshot snapshot, DateTimeOffset now, CancellationToken ct)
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
            return;
        }

        if (BrightnessIsManual) return;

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

        if (_lastAppliedBrightness == target) return;

        await _actuator.SetBrightnessAsync(target, ct).ConfigureAwait(false);
        _lastAppliedBrightness = target;
        _lastBrightnessChange = now;
        _journal.Write($"Brillo a {target}%.");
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
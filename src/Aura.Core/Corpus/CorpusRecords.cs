using System.Globalization;
using Aura.Core.Governance;

namespace Aura.Core.Corpus;

/// <summary>
/// Sensores de una muestra tal como se escriben en el JSONL. Todo lo que puede faltar es
/// nullable: un sensor que falla se graba como <c>null</c> y la partida sigue.
///
/// La traducción a <see cref="SensorSnapshot"/> es única y vive aquí, para que la grabación y la
/// verificación no puedan divergir en cómo interpretan un <c>null</c>.
/// </summary>
public sealed record CorpusSensors
{
    public PowerSource? Source { get; init; }
    public int? BatteryPercent { get; init; }
    public int? DischargeRateMw { get; init; }
    public double? CpuTotalPercent { get; init; }
    public double? ForegroundCpuPercent { get; init; }
    public int? ForegroundPid { get; init; }

    /// <summary>Contexto legible, no alimenta al gobernador.</summary>
    public string? ForegroundExe { get; init; }

    public bool? UserActive { get; init; }
    public double? IdleSeconds { get; init; }
    public int? BrightnessPercent { get; init; }
    public double? TemperatureC { get; init; }
    public uint? ThrottleReasons { get; init; }
    public bool ThrottleKnown { get; init; }
    public double? CpuQueueLength { get; init; }
    public double? DpcPercent { get; init; }

    /// <summary>Contexto: el gobernador no lo lee, pero describe la máquina.</summary>
    public int? ProcessCount { get; init; }

    /// <summary>Snapshot con el que se decidió. Valores por defecto documentados en <see cref="ToSnapshot"/>.</summary>
    public static SensorSnapshot ToSnapshot(CorpusSensors? sensors)
    {
        if (sensors is null) return Empty;

        return new SensorSnapshot(
            sensors.Source ?? PowerSource.Battery,
            sensors.BatteryPercent ?? -1,
            sensors.DischargeRateMw,
            sensors.CpuTotalPercent ?? 0,
            sensors.ForegroundCpuPercent ?? 0,
            sensors.ForegroundPid ?? 0,
            sensors.UserActive ?? false,
            TimeSpan.FromSeconds(sensors.IdleSeconds ?? 0),
            sensors.BrightnessPercent ?? -1,
            sensors.TemperatureC,
            sensors.ThrottleReasons ?? 0,
            sensors.ThrottleKnown,
            sensors.CpuQueueLength,
            sensors.DpcPercent);
    }

    /// <summary>Sin datos: batería (nunca se sube a rendimiento por suposición), sin pid, sin brillo.</summary>
    public static SensorSnapshot Empty { get; } = new(
        PowerSource.Battery, -1, null, 0, 0, 0, false, TimeSpan.Zero, -1, null);

    /// <summary>
    /// Inverso de <see cref="ToSnapshot"/> para los valores representables: los centinelas de
    /// "sin dato" del sensor (-1 en batería y brillo, pid 0) se escriben como <c>null</c>.
    /// </summary>
    public static CorpusSensors From(SensorSnapshot snapshot, string? foregroundExe = null, int? processCount = null) => new()
    {
        Source = snapshot.Source,
        BatteryPercent = snapshot.BatteryPercent >= 0 ? snapshot.BatteryPercent : null,
        DischargeRateMw = snapshot.DischargeRateMw,
        CpuTotalPercent = snapshot.CpuTotalPercent,
        ForegroundCpuPercent = snapshot.ForegroundCpuPercent,
        ForegroundPid = snapshot.ForegroundPid > 0 ? snapshot.ForegroundPid : null,
        ForegroundExe = foregroundExe,
        UserActive = snapshot.UserActive,
        IdleSeconds = snapshot.IdleTime.TotalSeconds,
        BrightnessPercent = snapshot.BrightnessPercent >= 0 ? snapshot.BrightnessPercent : null,
        TemperatureC = snapshot.TemperatureC,
        ThrottleReasons = snapshot.ThrottleKnown ? snapshot.ThrottleReasons : null,
        ThrottleKnown = snapshot.ThrottleKnown,
        CpuQueueLength = snapshot.CpuQueueLength,
        DpcPercent = snapshot.DpcPercent,
        ProcessCount = processCount
    };
}

/// <summary>Entrada del tick: el modo vigente tal como lo ve el gobernador antes de decidir.</summary>
public sealed record CorpusInput
{
    public AuraMode Mode { get; init; } = AuraMode.Auto;
}

/// <summary>Decisión congelada de un tick, campo a campo.</summary>
public sealed record CorpusDecision
{
    public AuraMode Mode { get; init; }
    public PowerProfile Profile { get; init; }
    public PowerProfile DesiredProfile { get; init; }
    public FluidityLevel Fluidity { get; init; }

    /// <summary>Brillo objetivo; <c>null</c> cuando Aura cede el control.</summary>
    public int? BrightnessTarget { get; init; }

    public bool BrightnessApplied { get; init; }
    public bool BrightnessManual { get; init; }
    public bool EcoQosEnabled { get; init; }
    public bool EcoQosUnderPressure { get; init; }
    public bool BoostWanted { get; init; }
    public ForegroundBoostLevel BoostLevel { get; init; }
    public bool HibernateRequested { get; init; }
    public string Reason { get; init; } = "";

    /// <summary>Llamadas que el gobernador hizo al actuador, en orden (siempre sobre DryRun).</summary>
    public IReadOnlyList<string> ActuatorCalls { get; init; } = Array.Empty<string>();

    public static CorpusDecision From(GovernorDecision decision, IReadOnlyList<string>? actuatorCalls = null) => new()
    {
        Mode = decision.Mode,
        Profile = decision.Profile,
        DesiredProfile = decision.DesiredProfile,
        Fluidity = decision.Fluidity,
        BrightnessTarget = decision.BrightnessTarget,
        BrightnessApplied = decision.BrightnessApplied,
        BrightnessManual = decision.BrightnessManual,
        EcoQosEnabled = decision.EcoQos.Enabled,
        EcoQosUnderPressure = decision.EcoQos.UnderPressure,
        BoostWanted = decision.Boost.Wanted,
        BoostLevel = decision.Boost.Level,
        HibernateRequested = decision.HibernateRequested,
        Reason = decision.Reason,
        ActuatorCalls = actuatorCalls ?? Array.Empty<string>()
    };

    /// <summary>Pares campo/valor en texto invariante. El verificador compara exactamente esto.</summary>
    public IReadOnlyList<(string Field, string Value)> Describe() => new[]
    {
        ("mode", Mode.ToString()),
        ("profile", Profile.ToString()),
        ("desiredProfile", DesiredProfile.ToString()),
        ("fluidity", Fluidity.ToString()),
        ("brightnessTarget", BrightnessTarget?.ToString(CultureInfo.InvariantCulture) ?? "null"),
        ("brightnessApplied", BrightnessApplied ? "true" : "false"),
        ("brightnessManual", BrightnessManual ? "true" : "false"),
        ("ecoQosEnabled", EcoQosEnabled ? "true" : "false"),
        ("ecoQosUnderPressure", EcoQosUnderPressure ? "true" : "false"),
        ("boostWanted", BoostWanted ? "true" : "false"),
        ("boostLevel", BoostLevel.ToString()),
        ("hibernateRequested", HibernateRequested ? "true" : "false"),
        ("reason", Reason),
        ("actuatorCalls", string.Join("|", ActuatorCalls))
    };
}

/// <summary>Coste observado del muestreo de este tick.</summary>
public sealed record CorpusSampleCost
{
    public double SensorMs { get; init; }
    public double TickMs { get; init; }
}

/// <summary>Una línea de muestra: sensores, entrada y decisión resultante.</summary>
public sealed record CorpusSample
{
    public int V { get; init; } = CorpusFormat.Version;
    public string Kind { get; init; } = CorpusFormat.SampleKind;
    public int I { get; init; }
    public DateTimeOffset At { get; init; }
    public CorpusInput Input { get; init; } = new();
    public CorpusSensors? Sensors { get; init; }
    public CorpusDecision Decision { get; init; } = new();
    public CorpusSampleCost? Cost { get; init; }

    /// <summary>Fallos de sensor en este tick. <c>null</c> cuando todo respondió.</summary>
    public IReadOnlyList<string>? Errors { get; init; }

    public SensorSnapshot ToSnapshot() => CorpusSensors.ToSnapshot(Sensors);
}

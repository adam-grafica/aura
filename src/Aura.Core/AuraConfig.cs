using Aura.Core.EcoQos;
using Aura.Core.Governance;

namespace Aura.Core;

public sealed record AuraConfig
{
    public int AcBrightness { get; init; } = 90;
    public int DcBrightness { get; init; } = 55;
    public int IdleDimBrightness { get; init; } = 30;
    public TimeSpan IdleDimAfter { get; init; } = TimeSpan.FromMinutes(2);
    // Seguimiento de demanda (sustituye a las rafagas con temporizador): entra cuando la carga
    // se sostiene y suelta tras una ventana de calma, sin alternar mientras el usuario trabaja.
    public int DemandEnterForegroundCpuPercent { get; init; } = 20;
    public int DemandEnterTotalCpuPercent { get; init; } = 50;
    public TimeSpan DemandEnterAfter { get; init; } = TimeSpan.FromSeconds(2);
    public TimeSpan DemandReleaseAfter { get; init; } = TimeSpan.FromSeconds(20);
    public int BatteryEcoPercent { get; init; } = 25;
    public int BatteryCriticalPercent { get; init; } = 5;
    public double ThermalThrottleC { get; init; } = 90;
    public double ThermalRecoverC { get; init; } = 80;
    public TimeSpan ReconcileEvery { get; init; } = TimeSpan.FromSeconds(60);
    public TimeSpan DriftGrace { get; init; } = TimeSpan.FromSeconds(30);
    public bool EnableEcoQos { get; init; } = true;

    // Prioridad del primer plano en corriente alterna: "above" (por defecto), "high" o "off".
    // El banco de latencia mostro la misma mejora con "above" (p95 20 -> 2,1 ms) que con "high"
    // (1,6 ms) y menos capacidad de adelantar al audio o a las herramientas del usuario.
    public string ForegroundBoost { get; init; } = "above";

    // FluidityGuard: cuando la cola de CPU o el tiempo en DPC suben, el fondo se limita más.
    public double PressureElevatedQueueLength { get; init; } = 4;
    public double PressureCriticalQueueLength { get; init; } = 8;
    public double PressureElevatedDpcPercent { get; init; } = 5;
    public double PressureCriticalDpcPercent { get; init; } = 12;
    public TimeSpan PressureEnterDwell { get; init; } = TimeSpan.FromSeconds(3);
    public TimeSpan PressureReleaseDwell { get; init; } = TimeSpan.FromSeconds(15);

    /// <summary>
    /// Reglas por aplicacion: patron -> eco | normal | nunca. Si esta vacio se usan las de Aura.
    /// Gana la primera que coincide.
    /// </summary>
    public IReadOnlyList<ProcessRuleConfig>? ProcessRules { get; init; }
    public bool HibernateInStandby { get; init; } = true;
    public TimeSpan HibernateAfter { get; init; } = TimeSpan.FromMinutes(20);

    public FluidityThresholds ToFluidityThresholds() => new()
    {
        ElevatedQueueLength = PressureElevatedQueueLength,
        CriticalQueueLength = PressureCriticalQueueLength,
        ElevatedDpcPercent = PressureElevatedDpcPercent,
        CriticalDpcPercent = PressureCriticalDpcPercent,
        ReleaseQueueLength = 2,
        ReleaseDpcPercent = 2,
        EnterDwell = PressureEnterDwell,
        ReleaseDwell = PressureReleaseDwell
    };

    public ProcessRuleSet ToRuleSet()
    {
        if (ProcessRules is null || ProcessRules.Count == 0) return ProcessRuleSet.Default;

        var rules = new List<ProcessRule>(ProcessRules.Count);
        foreach (var rule in ProcessRules)
        {
            if (string.IsNullOrWhiteSpace(rule.Pattern)) continue;
            rules.Add(new ProcessRule(rule.Pattern, rule.Action switch
            {
                "eco" => ProcessAction.Eco,
                "nunca" or "never" => ProcessAction.Never,
                _ => ProcessAction.Normal
            }));
        }

        return new ProcessRuleSet(rules);
    }

    public void Validate()
    {
        CheckRange(AcBrightness, 0, 100, nameof(AcBrightness));
        CheckRange(DcBrightness, 0, 100, nameof(DcBrightness));
        CheckRange(IdleDimBrightness, 0, 100, nameof(IdleDimBrightness));
        CheckRange(DemandEnterForegroundCpuPercent, 0, 100, nameof(DemandEnterForegroundCpuPercent));
        CheckRange(DemandEnterTotalCpuPercent, 0, 100, nameof(DemandEnterTotalCpuPercent));
        CheckRange(BatteryEcoPercent, 0, 100, nameof(BatteryEcoPercent));
        CheckRange(BatteryCriticalPercent, 0, 100, nameof(BatteryCriticalPercent));
        if (BatteryCriticalPercent >= BatteryEcoPercent)
            throw new ArgumentException("BatteryCriticalPercent debe ser menor que BatteryEcoPercent.");
        if (ThermalThrottleC <= 0 || ThermalRecoverC <= 0)
            throw new ArgumentOutOfRangeException(nameof(ThermalThrottleC), "Los umbrales térmicos deben ser positivos.");
        if (ThermalRecoverC >= ThermalThrottleC)
            throw new ArgumentException("ThermalRecoverC debe ser menor que ThermalThrottleC.");
        if (IdleDimAfter <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(IdleDimAfter));
        if (DemandEnterAfter <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(DemandEnterAfter));
        if (DemandReleaseAfter <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(DemandReleaseAfter));
        if (ReconcileEvery <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(ReconcileEvery));
        if (DriftGrace < TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(DriftGrace));
        if (HibernateAfter <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(HibernateAfter));
        if (PressureElevatedQueueLength <= 0 || PressureCriticalQueueLength <= 0)
            throw new ArgumentOutOfRangeException(nameof(PressureElevatedQueueLength), "Los umbrales de cola deben ser positivos.");
        if (PressureCriticalQueueLength <= PressureElevatedQueueLength)
            throw new ArgumentException("PressureCriticalQueueLength debe ser mayor que PressureElevatedQueueLength.");
        if (PressureCriticalDpcPercent <= PressureElevatedDpcPercent)
            throw new ArgumentException("PressureCriticalDpcPercent debe ser mayor que PressureElevatedDpcPercent.");
        if (PressureEnterDwell <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(PressureEnterDwell));
        if (PressureReleaseDwell <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(PressureReleaseDwell));
        if (ForegroundBoost is not ("off" or "above" or "high"))
            throw new ArgumentException("ForegroundBoost debe ser \"off\", \"above\" o \"high\".", nameof(ForegroundBoost));
    }

    private static void CheckRange(int value, int min, int max, string name)
    {
        if (value < min || value > max)
            throw new ArgumentOutOfRangeException(name, value, $"Debe estar entre {min} y {max}.");
    }
}

/// <summary>Regla de proceso tal como se escribe en config.json.</summary>
public sealed record ProcessRuleConfig
{
    public string Pattern { get; init; } = "";
    public string Action { get; init; } = "normal";
}

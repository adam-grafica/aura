namespace Aura.Core.Governance;

/// <summary>Lo que el gobernador pide al coordinador de EcoQoS en un tick.</summary>
public sealed record EcoQosDecision(bool Enabled, bool UnderPressure, int ForegroundPid);

/// <summary>Clase de prioridad que corresponde al primer plano en un tick (sin aplicarla).</summary>
public sealed record BoostDecision(bool Wanted, ForegroundBoostLevel Level);

/// <summary>
/// Decisión completa de un tick. Se publica para poder congelarla en el corpus de paridad: la
/// decisión tiene que ser función pura de la configuración, la secuencia de sensores y el reloj.
///
/// <see cref="BrightnessTarget"/> queda en <c>null</c> cuando Aura cede el control del brillo
/// (manual detectado o periodo de gracia): no hay objetivo que imponer.
/// </summary>
public sealed record GovernorDecision(
    AuraMode Mode,
    PowerProfile Profile,
    PowerProfile DesiredProfile,
    FluidityLevel Fluidity,
    int? BrightnessTarget,
    bool BrightnessApplied,
    bool BrightnessManual,
    EcoQosDecision EcoQos,
    BoostDecision Boost,
    bool HibernateRequested,
    string Reason)
{
    /// <summary>Estado antes del primer tick; sirve para no devolver <c>null</c> nunca.</summary>
    public static GovernorDecision Initial { get; } = new(
        AuraMode.Auto,
        PowerProfile.Eco,
        PowerProfile.Eco,
        FluidityLevel.Calm,
        null,
        false,
        false,
        new EcoQosDecision(false, false, 0),
        new BoostDecision(false, ForegroundBoostLevel.AboveNormal),
        false,
        "inicio");
}

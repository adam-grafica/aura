namespace Aura.Core.Persistence;

public sealed record AuraSnapshot(
    Guid OriginalScheme,
    Guid? AuraScheme,
    Guid? OriginalOverlay,
    int? OriginalBrightness,
    int? LastAuraBrightness,
    uint HibernateIdleDc,
    uint StandbyIdleDc,
    uint VideoIdleDc,
    DateTimeOffset CreatedAt,
    uint AdaptiveBrightnessDc = uint.MaxValue);
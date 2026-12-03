namespace Aura.Core.Power;

public interface IPowerPlanService
{
    Guid GetActiveScheme();
    Task<IReadOnlyDictionary<Guid, string>> ListAsync(CancellationToken ct);
    Task<bool> ExistsAsync(Guid scheme, CancellationToken ct);
    Task<Guid> EnsureAuraPlanAsync(CancellationToken ct);
    Task ActivateAsync(Guid scheme, CancellationToken ct);
    Task DeleteAsync(Guid scheme, CancellationToken ct);
    Task ApplyStaticValuesAsync(Guid scheme, AuraConfig config, CancellationToken ct);
    uint ReadAcValue(Guid scheme, Guid subGroup, Guid setting);
    uint ReadDcValue(Guid scheme, Guid subGroup, Guid setting);
    bool WriteAcValue(Guid scheme, Guid subGroup, Guid setting, uint value);
    bool WriteDcValue(Guid scheme, Guid subGroup, Guid setting, uint value);
}
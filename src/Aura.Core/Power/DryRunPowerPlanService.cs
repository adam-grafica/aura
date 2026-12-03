namespace Aura.Core.Power;

/// <summary>Envoltorio de solo lectura: simula cambios de plan sin tocar el sistema.</summary>
public sealed class DryRunPowerPlanService : IPowerPlanService
{
    private readonly IPowerPlanService _inner;
    private readonly IJournal _journal;

    public DryRunPowerPlanService(IPowerPlanService inner, IJournal journal)
    {
        _inner = inner;
        _journal = journal;
    }

    public Guid GetActiveScheme() => _inner.GetActiveScheme();

    public Task<IReadOnlyDictionary<Guid, string>> ListAsync(CancellationToken ct) => _inner.ListAsync(ct);

    public Task<bool> ExistsAsync(Guid scheme, CancellationToken ct) => _inner.ExistsAsync(scheme, ct);

    public Task<Guid> EnsureAuraPlanAsync(CancellationToken ct)
    {
        _journal.Write("[dry-run] duplicaría el plan Equilibrado como Aura Dynamic.");
        return Task.FromResult(Guid.NewGuid());
    }

    public Task ActivateAsync(Guid scheme, CancellationToken ct)
    {
        _journal.Write($"[dry-run] activaría el plan {scheme}.");
        return Task.CompletedTask;
    }

    public Task DeleteAsync(Guid scheme, CancellationToken ct)
    {
        _journal.Write($"[dry-run] eliminaría el plan {scheme}.");
        return Task.CompletedTask;
    }

    public Task ApplyStaticValuesAsync(Guid scheme, AuraConfig config, CancellationToken ct)
    {
        _journal.Write($"[dry-run] aplicaría valores estáticos al plan {scheme}.");
        return Task.CompletedTask;
    }

    public uint ReadAcValue(Guid scheme, Guid subGroup, Guid setting) => _inner.ReadAcValue(scheme, subGroup, setting);

    public uint ReadDcValue(Guid scheme, Guid subGroup, Guid setting) => _inner.ReadDcValue(scheme, subGroup, setting);

    public bool WriteAcValue(Guid scheme, Guid subGroup, Guid setting, uint value)
    {
        _journal.Write($"[dry-run] escribiría AC {setting} = {value}.");
        return true;
    }

    public bool WriteDcValue(Guid scheme, Guid subGroup, Guid setting, uint value)
    {
        _journal.Write($"[dry-run] escribiría DC {setting} = {value}.");
        return true;
    }
}
namespace Aura.Core.Persistence;

public interface ISnapshotStore
{
    Task SaveAsync(AuraSnapshot snapshot, CancellationToken ct);
    Task<AuraSnapshot?> LoadAsync(CancellationToken ct);
    Task DeleteAsync(CancellationToken ct);
}
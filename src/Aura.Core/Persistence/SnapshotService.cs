using Aura.Core.Power;

namespace Aura.Core.Persistence;

/// <summary>Captura el estado original y lo restaura de forma verificable.</summary>
public sealed class SnapshotService
{
    private readonly IPowerPlanService _plans;
    private readonly IActuator _actuator;
    private readonly ISnapshotStore _store;
    private readonly IJournal _journal;
    private readonly IClock _clock;

    public SnapshotService(IPowerPlanService plans, IActuator actuator, ISnapshotStore store, IJournal journal, IClock clock)
    {
        _plans = plans;
        _actuator = actuator;
        _store = store;
        _journal = journal;
        _clock = clock;
    }

    public async Task<AuraSnapshot> CaptureAsync(CancellationToken ct)
    {
        var original = _plans.GetActiveScheme();

        var snapshot = new AuraSnapshot(
            original,
            null,
            await _actuator.GetActualOverlayGuidAsync(ct).ConfigureAwait(false),
            await _actuator.GetBrightnessAsync(ct).ConfigureAwait(false),
            null,
            _plans.ReadDcValue(original, PowerSettingIds.SubSleep, PowerSettingIds.HibernateIdle),
            _plans.ReadDcValue(original, PowerSettingIds.SubSleep, PowerSettingIds.StandbyIdle),
            _plans.ReadDcValue(original, PowerSettingIds.SubSleep, PowerSettingIds.VideoIdle),
            _clock.Now,
            _plans.ReadDcValue(original, PowerSettingIds.SubVideo, PowerSettingIds.AdaptiveBrightness));

        await _store.SaveAsync(snapshot, ct).ConfigureAwait(false);
        _journal.Write($"Snapshot capturado del plan {original}.");
        return snapshot;
    }

    public async Task<AuraSnapshot> AttachAuraPlanAsync(AuraSnapshot snapshot, Guid auraScheme, CancellationToken ct)
    {
        var updated = snapshot with { AuraScheme = auraScheme };
        await _store.SaveAsync(updated, ct).ConfigureAwait(false);
        return updated;
    }

    public Task<AuraSnapshot?> LoadAsync(CancellationToken ct) => _store.LoadAsync(ct);

    public async Task<AuraSnapshot> RestoreAsync(CancellationToken ct)
    {
        var snapshot = await _store.LoadAsync(ct).ConfigureAwait(false)
            ?? throw new InvalidOperationException("No hay snapshot: no se puede restaurar.");

        RestorePlanValues(snapshot);

        if (snapshot.OriginalOverlay is Guid overlay)
            await _actuator.SetOverlayGuidAsync(overlay, ct).ConfigureAwait(false);

        var currentBrightness = await _actuator.GetBrightnessAsync(ct).ConfigureAwait(false);
        var brightnessWasManual = snapshot.LastAuraBrightness is int auraBrightness
            && currentBrightness is int current
            && current != auraBrightness;

        if (snapshot.OriginalBrightness is int originalBrightness && !brightnessWasManual)
        {
            await _actuator.SetBrightnessAsync(originalBrightness, ct).ConfigureAwait(false);
        }
        else if (brightnessWasManual)
        {
            _journal.Write("Brillo cambiado a mano: se respeta el valor actual en la restauración.");
        }

        if (await _plans.ExistsAsync(snapshot.OriginalScheme, ct).ConfigureAwait(false))
        {
            await _plans.ActivateAsync(snapshot.OriginalScheme, ct).ConfigureAwait(false);
        }
        else
        {
            await _plans.ActivateAsync(PowerSettingIds.BalancedScheme, ct).ConfigureAwait(false);
            _journal.Write($"El plan original {snapshot.OriginalScheme} ya no existe; se activa Equilibrado.");
        }

        if (snapshot.AuraScheme is Guid aura && await _plans.ExistsAsync(aura, ct).ConfigureAwait(false))
            await _plans.DeleteAsync(aura, ct).ConfigureAwait(false);

        _journal.Write("Restauración completada.");
        return snapshot;
    }

    private void RestorePlanValues(AuraSnapshot snapshot)
    {
        if (snapshot.HibernateIdleDc != uint.MaxValue)
            _plans.WriteDcValue(snapshot.OriginalScheme, PowerSettingIds.SubSleep, PowerSettingIds.HibernateIdle, snapshot.HibernateIdleDc);
        if (snapshot.StandbyIdleDc != uint.MaxValue)
            _plans.WriteDcValue(snapshot.OriginalScheme, PowerSettingIds.SubSleep, PowerSettingIds.StandbyIdle, snapshot.StandbyIdleDc);
        if (snapshot.VideoIdleDc != uint.MaxValue)
            _plans.WriteDcValue(snapshot.OriginalScheme, PowerSettingIds.SubSleep, PowerSettingIds.VideoIdle, snapshot.VideoIdleDc);
        if (snapshot.AdaptiveBrightnessDc != uint.MaxValue)
            _plans.WriteDcValue(snapshot.OriginalScheme, PowerSettingIds.SubVideo, PowerSettingIds.AdaptiveBrightness, snapshot.AdaptiveBrightnessDc);
    }
}
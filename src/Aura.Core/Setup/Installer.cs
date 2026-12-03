using Aura.Core.Persistence;
using Aura.Core.Power;

namespace Aura.Core.Setup;

public sealed class Installer
{
    private readonly IPowerPlanService _plans;
    private readonly SnapshotService _snapshots;
    private readonly TaskService _tasks;
    private readonly IJournal _journal;
    private readonly AuraConfig _config;

    public Installer(IPowerPlanService plans, SnapshotService snapshots, TaskService tasks, IJournal journal, AuraConfig config)
    {
        _plans = plans;
        _snapshots = snapshots;
        _tasks = tasks;
        _journal = journal;
        _config = config;
    }

    public static string TargetDirectory => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Aura");

    public static string TargetExecutable => Path.Combine(TargetDirectory, "Aura.exe");

    public async Task InstallAsync(string sourceExecutable, bool dryRun, CancellationToken ct)
    {
        if (dryRun)
        {
            _journal.Write($"[dry-run] capturaría snapshot y copiaría {sourceExecutable} a {TargetExecutable}.");
            _journal.Write("[dry-run] crearía la tarea elevada al logon con retraso de 10 s y reinicio 3x1min.");
            return;
        }

        var existing = await _snapshots.LoadAsync(ct).ConfigureAwait(false);
        Guid auraPlan;
        AuraSnapshot snapshot;

        if (existing?.AuraScheme is Guid knownPlan && await _plans.ExistsAsync(knownPlan, ct).ConfigureAwait(false))
        {
            snapshot = existing;
            auraPlan = knownPlan;
            _journal.Write("Snapshot existente reutilizado; no se sobrescribe el estado original.");
        }
        else
        {
            snapshot = await _snapshots.CaptureAsync(ct).ConfigureAwait(false);
            auraPlan = await _plans.EnsureAuraPlanAsync(ct).ConfigureAwait(false);
            await _snapshots.AttachAuraPlanAsync(snapshot, auraPlan, ct).ConfigureAwait(false);
        }

        await _plans.ApplyStaticValuesAsync(auraPlan, _config, ct).ConfigureAwait(false);
        await _plans.ActivateAsync(auraPlan, ct).ConfigureAwait(false);

        Directory.CreateDirectory(TargetDirectory);
        if (!string.Equals(Path.GetFullPath(sourceExecutable), Path.GetFullPath(TargetExecutable), StringComparison.OrdinalIgnoreCase))
            File.Copy(sourceExecutable, TargetExecutable, overwrite: true);

        await _tasks.CreateAsync(TargetExecutable, ct).ConfigureAwait(false);
        await _tasks.RunAsync(ct).ConfigureAwait(false);
        _journal.Write($"Aura instalado en {TargetDirectory} con el plan {auraPlan}.");
    }

    public async Task UninstallAsync(bool dryRun, CancellationToken ct)
    {
        if (dryRun)
        {
            _journal.Write("[dry-run] detendría la tarea, restauraría el snapshot, eliminaría la tarea y la carpeta.");
            return;
        }

        await _tasks.EndAsync(ct).ConfigureAwait(false);
        await _tasks.DeleteAsync(ct).ConfigureAwait(false);
        await _snapshots.RestoreAsync(ct).ConfigureAwait(false);

        var current = Environment.ProcessPath;
        var insideTarget = current is not null
            && Path.GetFullPath(current).StartsWith(Path.GetFullPath(TargetDirectory), StringComparison.OrdinalIgnoreCase);

        if (!insideTarget)
        {
            try
            {
                if (Directory.Exists(TargetDirectory)) Directory.Delete(TargetDirectory, recursive: true);
            }
            catch (Exception ex)
            {
                _journal.Write($"No se pudo borrar {TargetDirectory}: {ex.Message}");
            }
        }

        _journal.Write("Aura desinstalado y estado original restaurado.");
    }
}
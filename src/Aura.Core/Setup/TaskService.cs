using System.Diagnostics;
using System.Text;

namespace Aura.Core.Setup;

public sealed class TaskService
{
    public async Task<bool> ExistsAsync(CancellationToken ct)
    {
        var (exitCode, _) = await RunAsync($"/query /tn \"{ScheduledTask.TaskName}\"", ct);
        return exitCode == 0;
    }

    public async Task CreateAsync(string exePath, CancellationToken ct, string arguments = "--daemon")
        => await CreateFromXmlAsync(ScheduledTask.TaskName, ScheduledTask.BuildXml(exePath, arguments), ct);

    public async Task CreateEnsureAsync(string exePath, CancellationToken ct)
        => await CreateFromXmlAsync(ScheduledTask.EnsureTaskName, ScheduledTask.BuildEnsureXml(exePath, 10), ct);

    public async Task<bool> EnsureExistsAsync(CancellationToken ct)
    {
        var (exitCode, _) = await RunAsync($"/query /tn \"{ScheduledTask.EnsureTaskName}\"", ct);
        return exitCode == 0;
    }

    public Task DeleteEnsureAsync(CancellationToken ct) =>
        RunAsync($"/delete /tn \"{ScheduledTask.EnsureTaskName}\" /f", ct);

    private async Task CreateFromXmlAsync(string taskName, string xml, CancellationToken ct)
    {
        var path = Path.Combine(Path.GetTempPath(), $"aura-task-{Guid.NewGuid():N}.xml");
        await File.WriteAllTextAsync(path, xml, Encoding.Unicode, ct);

        try
        {
            var (exitCode, output) = await RunAsync($"/create /tn \"{taskName}\" /xml \"{path}\" /f", ct);
            if (exitCode != 0)
                throw new InvalidOperationException($"schtasks /create falló ({exitCode}): {output.Trim()}");
        }
        finally
        {
            try
            {
                File.Delete(path);
            }
            catch
            {
                // Temporal bloqueado: se limpia en el siguiente arranque.
            }
        }
    }

    public async Task RunAsync(CancellationToken ct)
    {
        var (exitCode, output) = await RunAsync($"/run /tn \"{ScheduledTask.TaskName}\"", ct);
        if (exitCode != 0)
            throw new InvalidOperationException($"schtasks /run falló ({exitCode}): {output.Trim()}");
    }

    public async Task EndAsync(CancellationToken ct)
    {
        await RunAsync($"/end /tn \"{ScheduledTask.TaskName}\"", ct);
    }

    public async Task DeleteAsync(CancellationToken ct)
    {
        await RunAsync($"/delete /tn \"{ScheduledTask.TaskName}\" /f", ct);
    }

    private static async Task<(int ExitCode, string Output)> RunAsync(string arguments, CancellationToken ct)
    {
        var info = new ProcessStartInfo("schtasks.exe", arguments)
        {
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true
        };

        using var process = Process.Start(info)
            ?? throw new InvalidOperationException("No se pudo iniciar schtasks.exe.");

        var output = await process.StandardOutput.ReadToEndAsync(ct);
        var error = await process.StandardError.ReadToEndAsync(ct);
        await process.WaitForExitAsync(ct);
        return (process.ExitCode, output + error);
    }
}
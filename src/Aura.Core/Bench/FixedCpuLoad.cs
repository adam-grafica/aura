using System.Security.Cryptography;

namespace Aura.Core.Bench;

/// <summary>Carga sintética de Duty Cycle fijo (porcentaje de un núcleo) para comparar modos.</summary>
internal sealed class FixedCpuLoad : IDisposable
{
    private readonly CancellationTokenSource _cancellation = new();
    private Task _worker = Task.CompletedTask;

    public FixedCpuLoad(double percentOfOneCore)
    {
        var duty = Math.Clamp(percentOfOneCore, 0, 100);
        if (duty <= 0) return;

        _worker = Task.Run(() => Loop(duty, _cancellation.Token));
    }

    private static void Loop(double duty, CancellationToken ct)
    {
        var buffer = new byte[256 * 1024];
        var busy = TimeSpan.FromMilliseconds(duty * 2);
        var idle = TimeSpan.FromMilliseconds((100 - duty) * 2);

        while (!ct.IsCancellationRequested)
        {
            var until = DateTime.UtcNow + busy;
            while (DateTime.UtcNow < until && !ct.IsCancellationRequested)
            {
                using var sha = SHA256.Create();
                sha.ComputeHash(buffer);
            }

            if (ct.WaitHandle.WaitOne(idle)) return;
        }
    }

    public void Dispose()
    {
        _cancellation.Cancel();
        try
        {
            _worker.Wait(TimeSpan.FromSeconds(1));
        }
        catch
        {
            // Trabajo en curso durante el cierre.
        }

        _cancellation.Dispose();
    }
}
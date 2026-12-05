using System.Text.Json;

namespace Aura.Core.Persistence;

/// <summary>
/// Última lectura de presión del daemon, publicada para que la consulta de estado no tenga que
/// pagar los 6 s de apertura del contador de cola en cada invocación. Es solo un espejo de lectura.
/// </summary>
public sealed record FluidityState(DateTimeOffset At, double? QueueLength, double? DpcPercent, string Level);

public sealed class FluidityStateStore
{
    private static readonly JsonSerializerOptions Options = new() { WriteIndented = true };

    private readonly string _path;

    public FluidityStateStore(string? path = null)
    {
        _path = path ?? Path.Combine(StoragePaths.DataDirectory, "fluidity.json");
    }

    public async Task SaveAsync(FluidityState state, CancellationToken ct)
    {
        var directory = Path.GetDirectoryName(_path);
        if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);

        var temporary = _path + ".tmp";
        await using (var stream = File.Create(temporary))
        {
            await JsonSerializer.SerializeAsync(stream, state, Options, ct);
            await stream.FlushAsync(ct);
        }

        File.Move(temporary, _path, overwrite: true);
    }

    public async Task<FluidityState?> LoadAsync(CancellationToken ct)
    {
        if (!File.Exists(_path)) return null;

        try
        {
            await using var stream = File.OpenRead(_path);
            return await JsonSerializer.DeserializeAsync<FluidityState>(stream, Options, ct);
        }
        catch
        {
            return null;
        }
    }
}
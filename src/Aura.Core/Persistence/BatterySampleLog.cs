using System.Text.Json;

namespace Aura.Core.Persistence;

/// <summary>Muestra puntual de batería. Se escribe solo cuando el equipo va con batería.</summary>
public sealed record BatterySample(DateTimeOffset At, int Percent, int RemainingMWh);

/// <summary>
/// Serie temporal de batería en formato JSONL (una línea por muestra). Sirve para reconstruir a
/// posteriori cuánto se gastó en espera y en qué tramo, sin depender de informes que exigen admin.
/// </summary>
public sealed class BatterySampleLog
{
    private static readonly JsonSerializerOptions Compact = new();

    private readonly string _path;

    public BatterySampleLog(string? path = null)
    {
        _path = path ?? Path.Combine(StoragePaths.DataDirectory, "battery-samples.jsonl");
    }

    public string Path_ => _path;

    public async Task AppendAsync(BatterySample sample, CancellationToken ct)
    {
        var directory = Path.GetDirectoryName(_path);
        if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);

        var line = JsonSerializer.Serialize(sample, Compact) + Environment.NewLine;
        await File.AppendAllTextAsync(_path, line, ct);
    }

    public async Task<IReadOnlyList<BatterySample>> LoadAsync(CancellationToken ct)
    {
        if (!File.Exists(_path)) return Array.Empty<BatterySample>();

        var samples = new List<BatterySample>();
        foreach (var line in await File.ReadAllLinesAsync(_path, ct))
        {
            if (string.IsNullOrWhiteSpace(line)) continue;
            try
            {
                if (JsonSerializer.Deserialize<BatterySample>(line, Compact) is BatterySample sample)
                    samples.Add(sample);
            }
            catch (JsonException)
            {
                // Línea a medio escribir por un corte de energía: se descarta y se sigue.
            }
        }

        return samples;
    }
}
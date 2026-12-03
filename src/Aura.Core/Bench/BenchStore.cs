using System.Text.Json;

namespace Aura.Core.Bench;

public sealed class BenchStore
{
    private static readonly JsonSerializerOptions Options = new() { WriteIndented = true };

    private readonly string _directory;

    public BenchStore(string? directory = null)
    {
        _directory = directory ?? StoragePaths.BenchDirectory;
    }

    public async Task<string> SaveAsync(BenchReport report, CancellationToken ct)
    {
        StoragePaths.EnsureDirectory(_directory);
        var path = Path.Combine(_directory, $"{report.CreatedAt:yyyyMMdd-HHmmss}-{Sanitize(report.Label)}.json");
        await File.WriteAllTextAsync(path, JsonSerializer.Serialize(report, Options), ct);
        return path;
    }

    public async Task<BenchReport> LoadAsync(string path, CancellationToken ct)
    {
        var json = await File.ReadAllTextAsync(path, ct);
        return JsonSerializer.Deserialize<BenchReport>(json, Options)
            ?? throw new InvalidOperationException($"Informe inválido: {path}");
    }

    private static string Sanitize(string label)
    {
        var invalid = Path.GetInvalidFileNameChars();
        return new string(label.Select(c => invalid.Contains(c) ? '-' : c).ToArray());
    }
}
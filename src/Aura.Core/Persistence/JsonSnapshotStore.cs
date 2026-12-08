using System.Text.Json;

namespace Aura.Core.Persistence;

public sealed class JsonSnapshotStore : ISnapshotStore
{
    private static readonly JsonSerializerOptions Options = new() { WriteIndented = true };

    private readonly string _path;

    public JsonSnapshotStore(string? path = null)
    {
        _path = path ?? Path.Combine(
            Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
            "Aura",
            "snapshot.json");
    }

    public string Path_ => _path;

    public async Task SaveAsync(AuraSnapshot snapshot, CancellationToken ct)
    {
        var directory = Path.GetDirectoryName(_path);
        if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);

        var temporary = _path + ".tmp";
        await using (var stream = File.Create(temporary))
        {
            await JsonSerializer.SerializeAsync(stream, snapshot, Options, ct);
            await stream.FlushAsync(ct);
        }

        File.Move(temporary, _path, overwrite: true);
    }

    public async Task<AuraSnapshot?> LoadAsync(CancellationToken ct)
    {
        if (!File.Exists(_path)) return null;

        try
        {
            await using var stream = File.OpenRead(_path);
            return await JsonSerializer.DeserializeAsync<AuraSnapshot>(stream, Options, ct);
        }
        catch (Exception ex) when (ex is JsonException or IOException or UnauthorizedAccessException)
        {
            // Un snapshot ilegible no puede tumbar al agente: se aparta con marca de
            // tiempo para poder diagnosticarlo y se sigue como si no hubiera estado original.
            Quarantine();
            return null;
        }
    }

    /// <summary>Aparta el archivo dañado sin borrarlo; si no se puede mover, no insiste.</summary>
    private void Quarantine()
    {
        try
        {
            var target = _path + ".bad-" + DateTimeOffset.UtcNow.ToString("yyyyMMdd-HHmmss");
            File.Move(_path, target, overwrite: true);
        }
        catch (Exception)
        {
            // Sin permisos o archivo bloqueado: se ignora y se devuelve null igualmente.
        }
    }

    public Task DeleteAsync(CancellationToken ct)
    {
        if (File.Exists(_path)) File.Delete(_path);
        return Task.CompletedTask;
    }
}
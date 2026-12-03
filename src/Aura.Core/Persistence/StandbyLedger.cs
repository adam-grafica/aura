using System.Text.Json;

namespace Aura.Core.Persistence;

/// <summary>Estado de batería antes de una posible suspensión, para contabilizar el drenaje real.</summary>
public sealed record StandbyRecord(DateTimeOffset At, PowerSource Source, int BatteryPercent, int RemainingMWh);

public sealed record StandbyDrain(TimeSpan Asleep, int Percent, double PercentPerHour);

/// <summary>
/// Guarda un marcador ligero cada pocos minutos. Al reanudar, la diferencia entre el marcador y el
/// estado actual da el drenaje en Modern Standby sin depender de informes que requieren admin.
/// </summary>
public sealed class StandbyLedger
{
    private static readonly JsonSerializerOptions Options = new() { WriteIndented = true };
    private static readonly TimeSpan MinimumGap = TimeSpan.FromMinutes(2);

    private readonly string _path;

    public StandbyLedger(string? path = null)
    {
        _path = path ?? Path.Combine(StoragePaths.DataDirectory, "standby.json");
    }

    public string Path_ => _path;

    public async Task SaveAsync(StandbyRecord record, CancellationToken ct)
    {
        var directory = Path.GetDirectoryName(_path);
        if (!string.IsNullOrEmpty(directory)) Directory.CreateDirectory(directory);

        var temporary = _path + ".tmp";
        await using (var stream = File.Create(temporary))
        {
            await JsonSerializer.SerializeAsync(stream, record, Options, ct);
            await stream.FlushAsync(ct);
        }

        File.Move(temporary, _path, overwrite: true);
    }

    public async Task<StandbyRecord?> LoadAsync(CancellationToken ct)
    {
        if (!File.Exists(_path)) return null;

        try
        {
            await using var stream = File.OpenRead(_path);
            return await JsonSerializer.DeserializeAsync<StandbyRecord>(stream, Options, ct);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>
    /// Solo cuenta como suspensión si el hueco supera dos minutos y ambos extremos estaban en
    /// batería. Un reinicio normal no debe contaminar la estadística.
    /// </summary>
    public static StandbyDrain? ComputeDrain(StandbyRecord previous, StandbyRecord current)
    {
        var asleep = current.At - previous.At;
        if (asleep < MinimumGap) return null;
        if (previous.Source != PowerSource.Battery || current.Source != PowerSource.Battery) return null;
        if (previous.BatteryPercent < 0 || current.BatteryPercent < 0) return null;

        var percent = previous.BatteryPercent - current.BatteryPercent;
        return new StandbyDrain(asleep, percent, percent / asleep.TotalHours);
    }
}
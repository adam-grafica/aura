using System.Diagnostics;
using System.Globalization;
using System.Xml.Linq;

namespace Aura.Core.Power;

/// <summary>
/// Un tramo de uso tal como lo registra Windows: activo, espera moderna (S0) o suspendido (S4).
/// <see cref="DischargeMWh"/> es la energia que Windows atribuye a ese tramo.
/// </summary>
public sealed record UsagePhase(
    string Kind,
    DateTime Start,
    TimeSpan Duration,
    bool OnAc,
    int ChargeMWh,
    int DischargeMWh,
    int FullChargeMWh)
{
    public double Watts => Duration.TotalSeconds <= 0
        ? 0
        : (DischargeMWh / 1000.0) / (Duration.TotalSeconds / 3600.0);

    public double PercentPerHour => FullChargeMWh <= 0 || Duration.TotalHours <= 0
        ? 0
        : (double)DischargeMWh / FullChargeMWh * 100.0 / Duration.TotalHours;

    public bool IsSleeping => Kind is "ConnectedStandby" or "Suspend";
}

/// <summary>
/// Lee el informe de batería de Windows (<c>powercfg /batteryreport /xml</c>), que es la fuente
/// autoritativa del consumo en espera. No requiere administrador y sobrevive a que el proceso se
/// congele: Windows registra los tramos aunque Aura esté suspendido.
/// </summary>
public sealed class BatteryReportReader
{
    private static readonly XNamespace Ns = "http://schemas.microsoft.com/battery/2012";

    public IReadOnlyList<UsagePhase> Read(int days = 7)
    {
        var path = Path.Combine(Path.GetTempPath(), $"aura-battery-{Guid.NewGuid():N}.xml");
        try
        {
            using var process = Process.Start(new ProcessStartInfo("powercfg", $"/batteryreport /output \"{path}\" /xml")
            {
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true
            });

            if (process is null) return Array.Empty<UsagePhase>();
            if (!process.WaitForExit(30000))
            {
                try { process.Kill(entireProcessTree: true); } catch { /* ya terminó */ }
                return Array.Empty<UsagePhase>();
            }

            if (!File.Exists(path)) return Array.Empty<UsagePhase>();
            return Parse(File.ReadAllText(path));
        }
        catch
        {
            // Sin informe: el consumidor decide qué hacer. Nunca rompe el daemon.
            return Array.Empty<UsagePhase>();
        }
        finally
        {
            try { if (File.Exists(path)) File.Delete(path); } catch { /* bloqueado */ }
        }
    }

    public static IReadOnlyList<UsagePhase> Parse(string xml)
    {
        var document = XDocument.Parse(xml);
        var phases = new List<UsagePhase>();

        foreach (var entry in document.Descendants(Ns + "UsageEntry"))
        {
            var kind = (string?)entry.Attribute("EntryType");
            var local = (string?)entry.Attribute("LocalTimestamp");
            var duration = (string?)entry.Attribute("Duration");
            if (kind is null || local is null || duration is null) continue;

            if (!DateTime.TryParseExact(local, "yyyy-MM-ddTHH:mm:ss", CultureInfo.InvariantCulture,
                    DateTimeStyles.None, out var start)) continue;
            if (!long.TryParse(duration, NumberStyles.Integer, CultureInfo.InvariantCulture, out var ticks)) continue;

            phases.Add(new UsagePhase(
                kind,
                start,
                TimeSpan.FromTicks(Math.Max(0, ticks)),
                (string?)entry.Attribute("Ac") == "1",
                ToInt(entry, "ChargeCapacity"),
                ToInt(entry, "Discharge"),
                ToInt(entry, "FullChargeCapacity")));
        }

        return phases.OrderBy(phase => phase.Start).ToArray();
    }

    private static int ToInt(XElement entry, string name) =>
        int.TryParse((string?)entry.Attribute(name), NumberStyles.Integer, CultureInfo.InvariantCulture, out var value)
            ? value
            : 0;

    /// <summary>
    /// Reconstruye el último episodio de ausencia relevante: el bloque de tramos consecutivos dormidos
    /// que dure al menos <paramref name="minimumMinutes"/>. Se ignoran los micro-tramos que Windows
    /// registra al reanudar, que si no falsean el total.
    /// </summary>
    public static IReadOnlyList<UsagePhase> LastSleepEpisode(
        IReadOnlyList<UsagePhase> phases, int minimumMinutes = 5)
    {
        if (phases.Count == 0) return Array.Empty<UsagePhase>();

        var blocks = new List<List<UsagePhase>>();
        List<UsagePhase>? current = null;

        foreach (var phase in phases)
        {
            if (phase.IsSleeping)
            {
                current ??= new List<UsagePhase>();
                current.Add(phase);
            }
            else if (current is not null)
            {
                blocks.Add(current);
                current = null;
            }
        }

        if (current is not null) blocks.Add(current);

        for (var index = blocks.Count - 1; index >= 0; index--)
        {
            if (blocks[index].Sum(phase => phase.Duration.TotalMinutes) >= minimumMinutes) return blocks[index];
        }

        return Array.Empty<UsagePhase>();
    }
}
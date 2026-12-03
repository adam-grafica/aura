namespace Aura.Core.EcoQos;

/// <summary>Decide a qué procesos de fondo se les puede aplicar EcoQoS.</summary>
public static class EcoQosPlanner
{
    public static IReadOnlyList<int> Plan(
        IReadOnlyList<ProcessInfo> processes,
        int foregroundPid,
        IReadOnlyCollection<int> foregroundTree,
        IReadOnlySet<string> curated,
        IReadOnlySet<string> neverThrottle)
    {
        var protectedPids = new HashSet<int>(foregroundTree) { foregroundPid };
        var result = new List<int>();

        foreach (var process in processes)
        {
            if (process.Pid <= 4 || protectedPids.Contains(process.Pid)) continue;
            if (string.IsNullOrWhiteSpace(process.Name)) continue;

            var name = process.Name.Trim();
            if (neverThrottle.Contains(name)) continue;
            if (!curated.Contains(name)) continue;

            result.Add(process.Pid);
        }

        return result;
    }
}
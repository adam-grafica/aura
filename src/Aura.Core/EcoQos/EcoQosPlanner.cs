namespace Aura.Core.EcoQos;

/// <summary>Decide a qué procesos se les puede aplicar EcoQoS.</summary>
public static class EcoQosPlanner
{
    /// <summary>
    /// Plan por reglas. <paramref name="underPressure"/> amplía el alcance: en calma solo se limita
    /// la lista curada, bajo presión también los procesos de fondo normales. Los <c>Never</c> y el
    /// árbol del primer plano quedan fuera siempre.
    /// </summary>
    public static IReadOnlyList<int> Plan(
        IReadOnlyList<ProcessInfo> processes,
        int foregroundPid,
        IReadOnlyCollection<int> foregroundTree,
        ProcessRuleSet rules,
        bool underPressure)
    {
        var protectedPids = new HashSet<int>(foregroundTree) { foregroundPid };
        var result = new List<int>();

        foreach (var process in processes)
        {
            if (process.Pid <= 4 || protectedPids.Contains(process.Pid)) continue;
            if (string.IsNullOrWhiteSpace(process.Name)) continue;
            if (!rules.ShouldThrottle(process.Name.Trim(), underPressure)) continue;

            result.Add(process.Pid);
        }

        return result;
    }

    /// <summary>
    /// Procesos a los que además se les aplica el modo de fondo de Windows. Solo la lista curada:
    /// bajar la prioridad de E/S a todo el fondo sería demasiado agresivo con los agentes de IA.
    /// </summary>
    public static IReadOnlyList<int> PlanBackground(
        IReadOnlyList<ProcessInfo> processes,
        int foregroundPid,
        IReadOnlyCollection<int> foregroundTree,
        ProcessRuleSet rules)
    {
        var protectedPids = new HashSet<int>(foregroundTree) { foregroundPid };
        var result = new List<int>();

        foreach (var process in processes)
        {
            if (process.Pid <= 4 || protectedPids.Contains(process.Pid)) continue;
            if (string.IsNullOrWhiteSpace(process.Name)) continue;
            if (rules.Resolve(process.Name.Trim()) != ProcessAction.Eco) continue;

            result.Add(process.Pid);
        }

        return result;
    }

    /// <summary>Compatibilidad: listas explícitas se traducen a reglas (nunca gana sobre curado).</summary>
    public static IReadOnlyList<int> Plan(
        IReadOnlyList<ProcessInfo> processes,
        int foregroundPid,
        IReadOnlyCollection<int> foregroundTree,
        IReadOnlySet<string> curated,
        IReadOnlySet<string> neverThrottle)
    {
        var rules = new List<ProcessRule>();
        foreach (var name in neverThrottle) rules.Add(new ProcessRule(name, ProcessAction.Never));
        foreach (var name in curated) rules.Add(new ProcessRule(name, ProcessAction.Eco));

        return Plan(processes, foregroundPid, foregroundTree, new ProcessRuleSet(rules), underPressure: false);
    }
}
using System.Management;

namespace Aura.Core.EcoQos;

public sealed class ProcessCatalog : IProcessCatalog
{
    private IReadOnlyList<(int Pid, int Parent)>? _parents;
    private DateTimeOffset _parentsAt = DateTimeOffset.MinValue;

    public IReadOnlyList<ProcessInfo> List()
    {
        var result = new List<ProcessInfo>();
        foreach (var process in System.Diagnostics.Process.GetProcesses())
        {
            using (process)
            {
                try
                {
                    result.Add(new ProcessInfo(process.Id, process.ProcessName));
                }
                catch
                {
                    // Proceso terminado durante la enumeración.
                }
            }
        }

        return result;
    }

    public IReadOnlyList<int> GetProcessTree(int rootPid)
    {
        if (rootPid <= 0) return Array.Empty<int>();

        var parents = ReadParents();
        var children = new Dictionary<int, List<int>>();
        foreach (var (pid, parent) in parents)
        {
            if (!children.TryGetValue(parent, out var list))
            {
                list = new List<int>();
                children[parent] = list;
            }

            list.Add(pid);
        }

        var tree = new List<int>();
        var queue = new Queue<int>();
        queue.Enqueue(rootPid);

        while (queue.Count > 0 && tree.Count < 512)
        {
            var current = queue.Dequeue();
            tree.Add(current);
            if (!children.TryGetValue(current, out var kids)) continue;
            foreach (var kid in kids) queue.Enqueue(kid);
        }

        return tree;
    }

    private IReadOnlyList<(int Pid, int Parent)> ReadParents()
    {
        if (_parents is not null && DateTimeOffset.Now - _parentsAt < TimeSpan.FromSeconds(15)) return _parents;

        var list = new List<(int, int)>();
        try
        {
            using var searcher = new ManagementObjectSearcher("root/CIMV2", "SELECT ProcessId, ParentProcessId FROM Win32_Process");
            foreach (ManagementObject item in searcher.Get())
            {
                using (item)
                {
                    var pid = Convert.ToInt32(item["ProcessId"]);
                    var parent = Convert.ToInt32(item["ParentProcessId"]);
                    list.Add((pid, parent));
                }
            }
        }
        catch
        {
            // Sin WMI devolvemos solo el árbol vacío.
        }

        _parents = list;
        _parentsAt = DateTimeOffset.Now;
        return list;
    }
}

public sealed class EcoQosCoordinator : IEcoQosCoordinator
{
    private static readonly TimeSpan RefreshInterval = TimeSpan.FromSeconds(30);

    private readonly IActuator _actuator;
    private readonly IProcessCatalog _catalog;
    private readonly ProcessRuleSet _rules;
    private readonly IBackgroundModeActuator? _background;
    private readonly HashSet<int> _throttled = new();
    private readonly HashSet<int> _backgrounded = new();
    private readonly object _gate = new();

    private DateTimeOffset _lastRefresh = DateTimeOffset.MinValue;
    private bool _lastPressure;

    public EcoQosCoordinator(
        IActuator actuator,
        IProcessCatalog catalog,
        ProcessRuleSet? rules = null,
        IBackgroundModeActuator? background = null)
    {
        _actuator = actuator;
        _catalog = catalog;
        _rules = rules ?? ProcessRuleSet.Default;
        _background = background;
    }

    public IReadOnlyCollection<int> ThrottledPids
    {
        get { lock (_gate) return _throttled.ToArray(); }
    }

    public async Task SyncAsync(bool enable, int foregroundPid, bool underPressure, CancellationToken ct)
    {
        if (!enable)
        {
            await ReleaseAllAsync(ct).ConfigureAwait(false);
            return;
        }

        // La presión manda: un cambio de estado se aplica en el acto, sin esperar el refresco
        // periódico. Es justo el momento en que la interfaz empieza a notarse lenta.
        var pressureChanged = underPressure != _lastPressure;
        if (!pressureChanged && DateTimeOffset.Now - _lastRefresh < RefreshInterval) return;

        _lastRefresh = DateTimeOffset.Now;
        _lastPressure = underPressure;

        var processes = _catalog.List();
        var tree = _catalog.GetProcessTree(foregroundPid);

        var ecoTarget = EcoQosPlanner.Plan(processes, foregroundPid, tree, _rules, underPressure);
        var bgTarget = _background is null
            ? Array.Empty<int>()
            : EcoQosPlanner.PlanBackground(processes, foregroundPid, tree, _rules);

        var desiredEco = new HashSet<int>(ecoTarget);
        var desiredBg = new HashSet<int>(bgTarget);

        int[] ecoOn, ecoOff, bgOn, bgOff;
        lock (_gate)
        {
            ecoOn = desiredEco.Where(pid => !_throttled.Contains(pid)).ToArray();
            ecoOff = _throttled.Where(pid => !desiredEco.Contains(pid)).ToArray();
            bgOn = desiredBg.Where(pid => !_backgrounded.Contains(pid)).ToArray();
            bgOff = _backgrounded.Where(pid => !desiredBg.Contains(pid)).ToArray();

            foreach (var pid in ecoOff) _throttled.Remove(pid);
            foreach (var pid in ecoOn) _throttled.Add(pid);
            foreach (var pid in bgOff) _backgrounded.Remove(pid);
            foreach (var pid in bgOn) _backgrounded.Add(pid);
        }

        foreach (var pid in ecoOn)
            await _actuator.SetEcoQosAsync(pid, true, ct).ConfigureAwait(false);

        foreach (var pid in ecoOff)
            await _actuator.SetEcoQosAsync(pid, false, ct).ConfigureAwait(false);

        if (_background is null) return;

        // El modo de fondo va después de EcoQoS: PROCESS_MODE_BACKGROUND_BEGIN también ajusta la
        // clase de prioridad, así que el último que escribe es el que define el resultado final.
        foreach (var pid in bgOn)
            _background.TrySet(pid, true);

        foreach (var pid in bgOff)
            _background.TrySet(pid, false);
    }

    public async Task ReleaseAllAsync(CancellationToken ct)
    {
        int[] ecoPids;
        int[] bgPids;
        lock (_gate)
        {
            ecoPids = _throttled.ToArray();
            bgPids = _backgrounded.ToArray();
            _throttled.Clear();
            _backgrounded.Clear();
        }

        foreach (var pid in bgPids)
            _background?.TrySet(pid, false);

        foreach (var pid in ecoPids)
            await _actuator.SetEcoQosAsync(pid, false, ct).ConfigureAwait(false);
    }
}
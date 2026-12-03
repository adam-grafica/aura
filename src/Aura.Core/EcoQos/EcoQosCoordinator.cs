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
    private readonly IReadOnlySet<string> _curated;
    private readonly IReadOnlySet<string> _neverThrottle;
    private readonly HashSet<int> _throttled = new();
    private readonly object _gate = new();
    private DateTimeOffset _lastRefresh = DateTimeOffset.MinValue;

    public EcoQosCoordinator(IActuator actuator, IProcessCatalog catalog, IReadOnlySet<string>? curated = null, IReadOnlySet<string>? neverThrottle = null)
    {
        _actuator = actuator;
        _catalog = catalog;
        _curated = curated ?? DefaultCurated;
        _neverThrottle = neverThrottle ?? DefaultNeverThrottle;
    }

    public static IReadOnlySet<string> DefaultCurated { get; } = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
    {
        "onedrive", "googledrivefs", "dropbox", "teams", "ms-teams", "slack", "discord", "spotify",
        "adobe cclibrary", "ccxprocess", "adobeupdateservice", "googleupdate", "microsoftedgeupdate",
        "docker desktop", "docker desktop backend", "jetbrains toolbox", "steam", "steamwebhelper"
    };

    public static IReadOnlySet<string> DefaultNeverThrottle { get; } = new HashSet<string>(StringComparer.OrdinalIgnoreCase)
    {
        "chrome", "msedge", "firefox", "zed", "code", "devenv", "explorer", "dwm", "csrss", "winlogon",
        "wininit", "services", "lsass", "svchost"
    };

    public IReadOnlyCollection<int> ThrottledPids
    {
        get { lock (_gate) return _throttled.ToArray(); }
    }

    public async Task SyncAsync(bool enable, int foregroundPid, CancellationToken ct)
    {
        if (!enable)
        {
            await ReleaseAllAsync(ct).ConfigureAwait(false);
            return;
        }

        if (DateTimeOffset.Now - _lastRefresh < RefreshInterval) return;
        _lastRefresh = DateTimeOffset.Now;

        var processes = _catalog.List();
        var tree = _catalog.GetProcessTree(foregroundPid);
        var target = EcoQosPlanner.Plan(processes, foregroundPid, tree, _curated, _neverThrottle);
        var desired = new HashSet<int>(target);

        int[] toEnable;
        int[] toDisable;
        lock (_gate)
        {
            toEnable = desired.Where(pid => !_throttled.Contains(pid)).ToArray();
            toDisable = _throttled.Where(pid => !desired.Contains(pid)).ToArray();

            foreach (var pid in toDisable) _throttled.Remove(pid);
            foreach (var pid in toEnable) _throttled.Add(pid);
        }

        foreach (var pid in toEnable)
            await _actuator.SetEcoQosAsync(pid, true, ct).ConfigureAwait(false);

        foreach (var pid in toDisable)
            await _actuator.SetEcoQosAsync(pid, false, ct).ConfigureAwait(false);
    }

    public async Task ReleaseAllAsync(CancellationToken ct)
    {
        int[] pids;
        lock (_gate)
        {
            pids = _throttled.ToArray();
            _throttled.Clear();
        }

        foreach (var pid in pids)
            await _actuator.SetEcoQosAsync(pid, false, ct).ConfigureAwait(false);
    }
}
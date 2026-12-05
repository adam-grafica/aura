namespace Aura.Core.EcoQos;

public enum ProcessAction
{
    /// <summary>Sin EcoQoS en calma; se le aplica solo cuando el sistema esta bajo presion.</summary>
    Normal,

    /// <summary>Siempre en EcoQoS: es el fondo que debe ceder el procesador.</summary>
    Eco,

    /// <summary>Nunca se limita. Para primer plano, terminales y Traycer.</summary>
    Never
}

public sealed record ProcessRule(string Pattern, ProcessAction Action);

/// <summary>
/// Reglas por aplicacion, en orden de prioridad: gana la primera que coincide.
///
/// El patron admite <c>*</c> (cualquier secuencia) y <c>?</c> (un caracter), sin expresiones
/// regulares: comparar nombres de proceso no debe costar ni poder fallar por un caracter especial.
/// </summary>
public sealed class ProcessRuleSet
{
    private readonly ProcessRule[] _rules;

    public ProcessRuleSet(IEnumerable<ProcessRule>? rules = null)
        => _rules = (rules ?? Array.Empty<ProcessRule>()).ToArray();

    public IReadOnlyList<ProcessRule> Rules => _rules;

    // Perezoso a proposito: los inicializadores estáticos corren en orden textual y Default se
    // declaraba antes que DefaultRules, así que se construía con una lista vacía.
    public static ProcessRuleSet Default => _default ??= new ProcessRuleSet(DefaultRules);

    private static ProcessRuleSet? _default;

    public ProcessAction Resolve(string name)
    {
        if (string.IsNullOrWhiteSpace(name)) return ProcessAction.Normal;

        foreach (var rule in _rules)
            if (Matches(rule.Pattern, name)) return rule.Action;

        return ProcessAction.Normal;
    }

    /// <summary>
    /// Si al proceso le toca EcoQoS. En calma solo la lista curada; bajo presion tambien los
    /// marcados como normales. Los <c>Never</c> no se tocan jamas, ni con el sistema saturado.
    /// </summary>
    public bool ShouldThrottle(string name, bool underPressure) => Resolve(name) switch
    {
        ProcessAction.Never => false,
        ProcessAction.Eco => true,
        _ => underPressure
    };

    public static IReadOnlyList<ProcessRule> DefaultRules { get; } = new ProcessRule[]
    {
        // --- Nunca: primer plano, terminales y la consola de control del servidor ---
        new("*traycer*", ProcessAction.Never),
        new("aura*", ProcessAction.Never),          // Aura no se domestica a sí misma
        new("audiodg", ProcessAction.Never),        // audio: un tirón aquí se oye
        new("msmpeng", ProcessAction.Never),        // Defender: seguridad primero
        new("nissrv", ProcessAction.Never),
        new("mpdefendercoreservice", ProcessAction.Never),
        new("securityhealthservice", ProcessAction.Never),
        new("chrome", ProcessAction.Never),
        new("msedge", ProcessAction.Never),
        new("firefox", ProcessAction.Never),
        new("zed", ProcessAction.Never),
        new("code", ProcessAction.Never),
        new("devenv", ProcessAction.Never),
        new("explorer", ProcessAction.Never),
        new("dwm", ProcessAction.Never),
        new("csrss", ProcessAction.Never),
        new("winlogon", ProcessAction.Never),
        new("wininit", ProcessAction.Never),
        new("services", ProcessAction.Never),
        new("lsass", ProcessAction.Never),
        new("svchost", ProcessAction.Never),
        new("windowsterminal", ProcessAction.Never),
        new("windows terminal", ProcessAction.Never),
        new("wt", ProcessAction.Never),
        new("conhost", ProcessAction.Never),
        new("powershell", ProcessAction.Never),
        new("pwsh", ProcessAction.Never),
        new("cmd", ProcessAction.Never),
        new("bash", ProcessAction.Never),
        new("wsl", ProcessAction.Never),
        new("wslhost", ProcessAction.Never),
        new("ssh", ProcessAction.Never),
        new("mintty", ProcessAction.Never),
        new("wezterm", ProcessAction.Never),
        new("alacritty", ProcessAction.Never),

        // --- Eco siempre: fondo que debe ceder el procesador ---
        new("onedrive", ProcessAction.Eco),
        new("googledrivefs", ProcessAction.Eco),
        new("dropbox", ProcessAction.Eco),
        new("teams", ProcessAction.Eco),
        new("ms-teams", ProcessAction.Eco),
        new("slack", ProcessAction.Eco),
        new("discord", ProcessAction.Eco),
        new("spotify", ProcessAction.Eco),
        new("adobe*", ProcessAction.Eco),
        new("ccxprocess", ProcessAction.Eco),
        new("googleupdate*", ProcessAction.Eco),
        new("microsoftedgeupdate*", ProcessAction.Eco),
        new("docker desktop*", ProcessAction.Eco),
        new("jetbrains toolbox", ProcessAction.Eco),
        new("steam", ProcessAction.Eco),
        new("steamwebhelper", ProcessAction.Eco),
        new("searchindexer", ProcessAction.Eco),
        new("compattelrunner", ProcessAction.Eco)
    };

    public static bool Matches(string pattern, string name)
    {
        if (string.IsNullOrEmpty(pattern)) return false;
        if (pattern == "*") return true;

        // Coincidencia glob iterativa con retroceso, O(n*m) en el peor caso y sin asignaciones
        // en el camino comun.
        int p = 0, n = 0, star = -1, match = 0;

        while (n < name.Length)
        {
            if (p < pattern.Length && (pattern[p] == '?' || char.ToLowerInvariant(pattern[p]) == char.ToLowerInvariant(name[n])))
            {
                p++;
                n++;
            }
            else if (p < pattern.Length && pattern[p] == '*')
            {
                star = p++;
                match = n;
            }
            else if (star >= 0)
            {
                p = star + 1;
                n = ++match;
            }
            else
            {
                return false;
            }
        }

        while (p < pattern.Length && pattern[p] == '*') p++;
        return p == pattern.Length;
    }
}
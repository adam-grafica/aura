using Aura.Core;
using Aura.Core.EcoQos;

namespace Aura.Core.Tests;

public class ProcessRuleSetTests
{
    [Theory]
    [InlineData("traycer")]
    [InlineData("Traycer")]
    [InlineData("traycer-helper")]
    [InlineData("chrome")]
    [InlineData("zed")]
    [InlineData("code")]
    [InlineData("pwsh")]
    [InlineData("windowsterminal")]
    [InlineData("aura")]
    [InlineData("Aura.Cli")]
    [InlineData("audiodg")]
    [InlineData("MsMpEng")]
    public void Default_NeverTouchesForegroundTerminalOrTraycer(string name)
        => Assert.Equal(ProcessAction.Never, ProcessRuleSet.Default.Resolve(name));

    [Theory]
    [InlineData("onedrive")]
    [InlineData("spotify")]
    [InlineData("Adobe Desktop Service")]
    [InlineData("GoogleUpdate")]
    [InlineData("SearchIndexer")]
    public void Default_MarksBackgroundAsEco(string name)
        => Assert.Equal(ProcessAction.Eco, ProcessRuleSet.Default.Resolve(name));

    [Fact]
    public void Unknown_IsNormal_AndOnlyThrottledUnderPressure()
    {
        Assert.Equal(ProcessAction.Normal, ProcessRuleSet.Default.Resolve("mi-agente"));
        Assert.False(ProcessRuleSet.Default.ShouldThrottle("mi-agente", underPressure: false));
        Assert.True(ProcessRuleSet.Default.ShouldThrottle("mi-agente", underPressure: true));
    }

    [Fact]
    public void Never_WinsEvenUnderPressure()
        => Assert.False(ProcessRuleSet.Default.ShouldThrottle("traycer", underPressure: true));

    [Fact]
    public void Eco_IsThrottledEvenInCalm()
        => Assert.True(ProcessRuleSet.Default.ShouldThrottle("onedrive", underPressure: false));

    [Theory]
    [InlineData("*", "cualquiera", true)]
    [InlineData("adobe*", "adobe cclibrary", true)]
    [InlineData("adobe*", "adobe", true)]
    [InlineData("*traycer*", "mi-traycer-x", true)]
    [InlineData("z?d", "zed", true)]
    [InlineData("z?d", "zd", false)]
    [InlineData("code", "codex", false)]
    public void Glob_MatchesAsExpected(string pattern, string name, bool matches)
        => Assert.Equal(matches, ProcessRuleSet.Matches(pattern, name));

    [Fact]
    public void FirstMatchingRuleWins()
    {
        var rules = new ProcessRuleSet(new[]
        {
            new ProcessRule("mi-agente", ProcessAction.Never),
            new ProcessRule("mi-*", ProcessAction.Eco)
        });

        Assert.Equal(ProcessAction.Never, rules.Resolve("mi-agente"));
        Assert.Equal(ProcessAction.Eco, rules.Resolve("mi-otro"));
    }

    [Fact]
    public void Config_RulesAreMappedFromJsonShape()
    {
        var config = new AuraConfig
        {
            ProcessRules = new[]
            {
                new ProcessRuleConfig { Pattern = "traycer*", Action = "nunca" },
                new ProcessRuleConfig { Pattern = "obs", Action = "eco" },
                new ProcessRuleConfig { Pattern = "*", Action = "normal" }
            }
        };

        var rules = config.ToRuleSet();

        Assert.Equal(ProcessAction.Never, rules.Resolve("traycer"));
        Assert.Equal(ProcessAction.Eco, rules.Resolve("obs"));
        Assert.Equal(ProcessAction.Normal, rules.Resolve("otra-cosa"));
    }

    [Fact]
    public void EmptyConfig_FallsBackToDefaults()
        => Assert.Equal(ProcessAction.Never, new AuraConfig().ToRuleSet().Resolve("chrome"));

    [Fact]
    public void Validate_RejectsInvertedPressureThresholds()
    {
        Assert.Throws<ArgumentException>(() => new AuraConfig
        {
            PressureElevatedQueueLength = 8,
            PressureCriticalQueueLength = 4
        }.Validate());
    }
}
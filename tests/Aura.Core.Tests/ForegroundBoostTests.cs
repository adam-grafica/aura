using System.Diagnostics;
using Aura.Core;
using Aura.Core.Actuators;

namespace Aura.Core.Tests;

public class ForegroundBoostTests
{
    [Theory]
    [InlineData("audiodg")]
    [InlineData("MsMpEng")]
    [InlineData("MsMpEng.exe")]
    [InlineData("csrss")]
    [InlineData("dwm")]
    public void ProtectedProcesses_AreNeverTouched(string name)
        => Assert.True(ForegroundBoostActuator.IsProtected(name));

    [Theory]
    [InlineData("chrome")]
    [InlineData("Code")]
    [InlineData("explorer")]
    public void UserProcesses_CanBeBoosted(string name)
        => Assert.False(ForegroundBoostActuator.IsProtected(name));

    [Fact]
    public void Hold_Self_IsRefused()
    {
        using var boost = new ForegroundBoostActuator();
        Assert.False(boost.Hold(Environment.ProcessId, ForegroundBoostLevel.High));
        Assert.False(boost.Release());
    }

    [Fact]
    public void Hold_RaisesAndRestoresARealProcess()
    {
        using var child = Process.Start(new ProcessStartInfo("cmd.exe", "/c ping -n 30 127.0.0.1 > nul")
        {
            UseShellExecute = false,
            CreateNoWindow = true
        });
        Assert.NotNull(child);

        try
        {
            using var boost = new ForegroundBoostActuator();
            Assert.True(boost.Hold(child!.Id, ForegroundBoostLevel.High));
            Assert.Equal(ProcessPriorityClass.High, child.PriorityClass);

            Assert.True(boost.Release());

            // El objeto Process cachea la clase de prioridad leida; uno nuevo consulta la real.
            using var fresh = Process.GetProcessById(child.Id);
            Assert.Equal(ProcessPriorityClass.Normal, fresh.PriorityClass);
        }
        finally
        {
            try { if (!child!.HasExited) child.Kill(); } catch { }
        }
    }

    [Fact]
    public void Hold_InvalidPid_IsRefused()
    {
        using var boost = new ForegroundBoostActuator();
        Assert.False(boost.Hold(0, ForegroundBoostLevel.AboveNormal));
    }
}

using System.Threading;
using System.Windows;

namespace Aura.App;

public partial class App : System.Windows.Application
{
    private Mutex? _singleInstance;

    protected override void OnStartup(StartupEventArgs e)
    {
        // Una sola instancia: dos paneles abiertos pelearían por el mismo pipe.
        _singleInstance = new Mutex(initiallyOwned: true, @"Local\Aura.Panel", out var created);
        if (!created)
        {
            Shutdown();
            return;
        }

        base.OnStartup(e);
    }

    protected override void OnExit(ExitEventArgs e)
    {
        _singleInstance?.Dispose();
        base.OnExit(e);
    }
}

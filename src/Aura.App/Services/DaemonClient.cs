using Aura.Core.Ipc;

namespace Aura.App.Services;

/// <summary>
/// Conexión con el daemon. Reconecta sola: el daemon se reinicia al instalar o al actualizar,
/// y el panel no debe quedarse muerto por eso.
/// </summary>
public sealed class DaemonClient : IDisposable
{
    private static readonly TimeSpan ConnectTimeout = TimeSpan.FromMilliseconds(400);

    private AuraIpcClient _client = new();
    private bool _connected;

    public bool Connected => _connected;

    public async Task<AuraStatus?> PollAsync(CancellationToken ct)
    {
        if (!await EnsureAsync(ct).ConfigureAwait(false)) return null;

        var reply = await _client.RequestAsync(new AuraRequest("status"), ct).ConfigureAwait(false);
        if (reply is null)
        {
            Reset();
            return null;
        }

        return reply.Ok ? reply.Status : null;
    }

    public async Task<AuraStatus?> SetModeAsync(string mode, CancellationToken ct)
    {
        if (!await EnsureAsync(ct).ConfigureAwait(false)) return null;

        var reply = await _client.RequestAsync(new AuraRequest("mode", mode), ct).ConfigureAwait(false);
        if (reply is null)
        {
            Reset();
            return null;
        }

        return reply.Ok ? reply.Status : null;
    }

    private async Task<bool> EnsureAsync(CancellationToken ct)
    {
        if (_connected) return true;

        _connected = await _client.ConnectAsync(ConnectTimeout, ct).ConfigureAwait(false);
        return _connected;
    }

    private void Reset()
    {
        _client.Dispose();
        _client = new AuraIpcClient();
        _connected = false;
    }

    public void Dispose() => _client.Dispose();
}

using System.Drawing;
using System.Windows.Forms;

namespace Aura.App.Tray;

/// <summary>Icono de bandeja con el color del estado y acciones mínimas.</summary>
public sealed class TrayIcon : IDisposable
{
    private readonly NotifyIcon _icon;
    private readonly Icon _green;
    private readonly Icon _amber;
    private readonly Icon _red;

    public TrayIcon(Action open, Action togglePause, Action exit)
    {
        _green = MakeIcon(Color.FromArgb(0x7B, 0xD8, 0x8F));
        _amber = MakeIcon(Color.FromArgb(0xE8, 0xB2, 0x5C));
        _red = MakeIcon(Color.FromArgb(0xE5, 0x67, 0x4F));

        var menu = new ContextMenuStrip();
        menu.Items.Add("Abrir Aura", null, (_, _) => open());
        menu.Items.Add("Pausar / reanudar", null, (_, _) => togglePause());
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("Salir", null, (_, _) => exit());

        _icon = new NotifyIcon
        {
            Icon = _green,
            Text = "Aura",
            Visible = true,
            ContextMenuStrip = menu
        };
        _icon.DoubleClick += (_, _) => open();
    }

    private string? _lastTooltip;
    private Icon? _lastIcon;

    public void Update(string tooltip, int percent, bool paused)
    {
        var text = tooltip.Length > 120 ? tooltip[..120] : tooltip;
        if (text != _lastTooltip)
        {
            _icon.Text = text;
            _lastTooltip = text;
        }

        var icon = paused ? _red : percent <= 20 ? _red : percent <= 40 ? _amber : _green;
        if (!ReferenceEquals(icon, _lastIcon))
        {
            _icon.Icon = icon;
            _lastIcon = icon;
        }
    }

    private static Icon MakeIcon(Color color)
    {
        using var bitmap = new Bitmap(16, 16);
        using (var graphics = Graphics.FromImage(bitmap))
        {
            graphics.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            graphics.Clear(Color.Transparent);
            using var brush = new SolidBrush(color);
            graphics.FillEllipse(brush, 2, 2, 12, 12);
        }

        var handle = bitmap.GetHicon();
        return (Icon)Icon.FromHandle(handle).Clone();
    }

    public void Dispose()
    {
        _icon.Visible = false;
        _icon.Dispose();
        _green.Dispose();
        _amber.Dispose();
        _red.Dispose();
    }
}

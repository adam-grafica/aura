using System.Windows;
using System.Windows.Media;
using Brush = System.Windows.Media.Brush;
using Brushes = System.Windows.Media.Brushes;
using Color = System.Windows.Media.Color;
using Pen = System.Windows.Media.Pen;
using Point = System.Windows.Point;

namespace Aura.App.Controls;

/// <summary>Línea de 60 s sin ejes: la forma importa más que el número.</summary>
public sealed class Sparkline : FrameworkElement
{
    public IReadOnlyList<double> Values { get; set; } = Array.Empty<double>();
    public double Maximum { get; set; } = 100;
    public Brush Stroke { get; set; } = Brushes.SteelBlue;
    public Brush Fill { get; set; } = Brushes.Transparent;

    public void Set(IReadOnlyList<double> values, double maximum)
    {
        Values = values;
        Maximum = Math.Max(1, maximum);
        InvalidateVisual();
    }

    protected override void OnRender(DrawingContext dc)
    {
        if (ActualWidth <= 1 || ActualHeight <= 1) return;

        var grid = new Pen(new SolidColorBrush(Color.FromRgb(0x2A, 0x2E, 0x35)), 1);
        dc.DrawLine(grid, new Point(0, ActualHeight / 2), new Point(ActualWidth, ActualHeight / 2));

        if (Values.Count < 2) return;

        var step = ActualWidth / Math.Max(1, Values.Count - 1);
        var points = new Point[Values.Count];
        for (var i = 0; i < Values.Count; i++)
        {
            var value = Math.Clamp(Values[i], 0, Maximum);
            points[i] = new Point(i * step, ActualHeight - value / Maximum * (ActualHeight - 2) - 1);
        }

        var line = new StreamGeometry();
        using (var context = line.Open())
        {
            context.BeginFigure(points[0], isFilled: false, isClosed: false);
            context.PolyLineTo(points.Skip(1).ToArray(), true, false);
        }

        line.Freeze();
        dc.DrawGeometry(null, new Pen(Stroke, 1.5), line);
    }
}

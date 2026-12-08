using System.Security;
using System.Security.Principal;
using System.Xml.Linq;

namespace Aura.Core.Setup;

public static class ScheduledTask
{
    public const string TaskName = "Aura Agent";

    public static string BuildXml(string exePath, string arguments = "--daemon", string? userId = null)
    {
        var escapedPath = SecurityElement.Escape(exePath) ?? exePath;
        var escapedArguments = SecurityElement.Escape(arguments) ?? arguments;
        var sid = userId ?? WindowsIdentity.GetCurrent().User?.Value ?? "S-1-5-32-544";

        var document = new XDocument(
            new XElement(XName.Get("Task", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                new XAttribute("version", "1.2"),
                new XElement(XName.Get("RegistrationInfo", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                    new XElement(XName.Get("Description", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                        "Agente autónomo de energía y fluidez Aura"),
                    new XElement(XName.Get("URI", "http://schemas.microsoft.com/windows/2004/02/mit/task"), @"\Aura Agent")),
                new XElement(XName.Get("Triggers", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                    new XElement(XName.Get("LogonTrigger", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                        new XElement(XName.Get("Enabled", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "true"),
                        new XElement(XName.Get("Delay", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "PT10S"))),
                new XElement(XName.Get("Principals", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                    new XElement(XName.Get("Principal", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                        new XAttribute("id", "Author"),
                        new XElement(XName.Get("UserId", "http://schemas.microsoft.com/windows/2004/02/mit/task"), sid),
                        new XElement(XName.Get("LogonType", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "InteractiveToken"),
                        new XElement(XName.Get("RunLevel", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "HighestAvailable"))),
                new XElement(XName.Get("Settings", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                    new XElement(XName.Get("MultipleInstancesPolicy", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "IgnoreNew"),
                    new XElement(XName.Get("DisallowStartIfOnBatteries", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "false"),
                    new XElement(XName.Get("StopIfGoingOnBatteries", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "false"),
                    new XElement(XName.Get("AllowHardTerminate", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "true"),
                    new XElement(XName.Get("StartWhenAvailable", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "true"),
                    new XElement(XName.Get("ExecutionTimeLimit", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "PT0S"),
                    new XElement(XName.Get("RestartOnFailure", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                        new XElement(XName.Get("Interval", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "PT1M"),
                        new XElement(XName.Get("Count", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "3")),
                    new XElement(XName.Get("IdleSettings", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                        new XElement(XName.Get("StopOnIdleEnd", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "false"),
                        new XElement(XName.Get("RestartOnIdle", "http://schemas.microsoft.com/windows/2004/02/mit/task"), "false"))),
                new XElement(XName.Get("Actions", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                    new XElement(XName.Get("Exec", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                        new XElement(XName.Get("Command", "http://schemas.microsoft.com/windows/2004/02/mit/task"), escapedPath),
                        new XElement(XName.Get("Arguments", "http://schemas.microsoft.com/windows/2004/02/mit/task"), escapedArguments),
                        new XElement(XName.Get("WorkingDirectory", "http://schemas.microsoft.com/windows/2004/02/mit/task"),
                            Path.GetDirectoryName(exePath) ?? string.Empty)))));

        return document.Declaration is null
            ? "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n" + document
            : document.ToString();
    }

    public const string EnsureTaskName = "Aura Ensure";

    /// <summary>
    /// Tarea del vigilante: ejecuta <c>aura ensure</c> cada pocos minutos. Es silenciosa cuando el
    /// agente late y solo interviene cuando falta el latido, está viejo o el proceso desapareció.
    /// No se solapa consigo misma y no se detiene al pasar a batería.
    /// </summary>
    public static string BuildEnsureXml(string exePath, int intervalMinutes, string? userId = null, DateTimeOffset? startAt = null)
    {
        static XName E(string name) => XName.Get(name, "http://schemas.microsoft.com/windows/2004/02/mit/task");

        var escapedPath = SecurityElement.Escape(exePath) ?? exePath;
        var sid = userId ?? WindowsIdentity.GetCurrent().User?.Value ?? "S-1-5-32-544";
        var start = (startAt ?? DateTimeOffset.Now).AddMinutes(2);
        var interval = Math.Max(1, intervalMinutes);

        var document = new XDocument(
            new XElement(E("Task"), new XAttribute("version", "1.2"),
                new XElement(E("RegistrationInfo"),
                    new XElement(E("Description"), "Vigilante de Aura: levanta el agente si deja de latir"),
                    new XElement(E("URI"), @"\Aura Ensure")),
                new XElement(E("Triggers"),
                    new XElement(E("CalendarTrigger"),
                        new XElement(E("StartBoundary"), start.ToString("yyyy-MM-ddTHH:mm:ss")),
                        new XElement(E("Enabled"), "true"),
                        new XElement(E("ScheduleByDay"), new XElement(E("DaysInterval"), "1")),
                        new XElement(E("Repetition"),
                            new XElement(E("Interval"), $"PT{interval}M"),
                            new XElement(E("Duration"), "P1D"),
                            new XElement(E("StopAtDurationEnd"), "false")))),
                new XElement(E("Principals"),
                    new XElement(E("Principal"), new XAttribute("id", "Author"),
                        new XElement(E("UserId"), sid),
                        new XElement(E("LogonType"), "InteractiveToken"),
                        new XElement(E("RunLevel"), "HighestAvailable"))),
                new XElement(E("Settings"),
                    new XElement(E("MultipleInstancesPolicy"), "IgnoreNew"),
                    new XElement(E("DisallowStartIfOnBatteries"), "false"),
                    new XElement(E("StopIfGoingOnBatteries"), "false"),
                    new XElement(E("AllowHardTerminate"), "true"),
                    new XElement(E("StartWhenAvailable"), "true"),
                    new XElement(E("ExecutionTimeLimit"), "PT5M"),
                    new XElement(E("Hidden"), "true"),
                    new XElement(E("IdleSettings"),
                        new XElement(E("StopOnIdleEnd"), "false"),
                        new XElement(E("RestartOnIdle"), "false"))),
                new XElement(E("Actions"),
                    new XElement(E("Exec"),
                        new XElement(E("Command"), escapedPath),
                        new XElement(E("Arguments"), "ensure"),
                        new XElement(E("WorkingDirectory"), Path.GetDirectoryName(exePath) ?? string.Empty)))));

        return "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n" + document;
    }}
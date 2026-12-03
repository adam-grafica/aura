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
}
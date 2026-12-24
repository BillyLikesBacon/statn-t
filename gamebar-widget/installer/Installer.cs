using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Security.Cryptography.X509Certificates;
using System.Windows.Forms;

internal static class Program
{
    private const string PackageName = "R6Overlay.DamageWidget";

    [STAThread]
    private static int Main(string[] args)
    {
        var silent = Array.IndexOf(args, "/S") >= 0 || Array.IndexOf(args, "--silent") >= 0;
        var temp = Path.Combine(Path.GetTempPath(), "R6DamageOverlaySetup-" + Guid.NewGuid().ToString("N"));
        try
        {
            Directory.CreateDirectory(temp);
            var msix = Path.Combine(temp, "R6DamageWidget.msix");
            var cer = Path.Combine(temp, "R6OverlayDev.cer");
            var script = Path.Combine(temp, "install.ps1");
            Extract("R6DamageWidget.msix", msix);
            Extract("R6OverlayDev.cer", cer);

            TrustCertificate(cer);
            StopRunningProcesses();

            var escapedMsix = msix.Replace("'", "''");
            File.WriteAllText(script,
                "$ErrorActionPreference = 'Stop'\r\n" +
                "$msix = '" + escapedMsix + "'\r\n" +
                "try {\r\n" +
                "  Add-AppxPackage -Path $msix -ForceUpdateFromAnyVersion -ForceApplicationShutdown\r\n" +
                "} catch {\r\n" +
                "  Get-AppxPackage " + PackageName + " | Remove-AppxPackage -ErrorAction SilentlyContinue\r\n" +
                "  Add-AppxPackage -Path $msix -ForceApplicationShutdown\r\n" +
                "}\r\n" +
                "$pkg = Get-AppxPackage " + PackageName + "\r\n" +
                "if (-not $pkg) { throw 'The package was not installed.' }\r\n" +
                "Write-Output ('INSTALLED ' + $pkg.PackageFullName)\r\n");

            var start = new ProcessStartInfo(
                "powershell.exe",
                "-NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"" + script + "\"");
            start.UseShellExecute = false;
            start.CreateNoWindow = true;
            start.RedirectStandardOutput = true;
            start.RedirectStandardError = true;
            using (var process = Process.Start(start))
            {
                var output = process.StandardOutput.ReadToEnd();
                var error = process.StandardError.ReadToEnd();
                process.WaitForExit();
                if (process.ExitCode != 0)
                {
                    throw new InvalidOperationException(
                        "Windows rejected the package install." + Environment.NewLine + Environment.NewLine + error + output);
                }
            }

            if (!silent)
            {
                MessageBox.Show(
                    "R6 Damage Overlay is installed." + Environment.NewLine + Environment.NewLine +
                    "Open Xbox Game Bar with Win+G and pick R6 Damage Overlay from the Widget menu." + Environment.NewLine +
                    "It starts on its own and reads new match replays.",
                    "R6 Damage Overlay Setup",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Information);
            }
            return 0;
        }
        catch (Exception error)
        {
            if (!silent)
            {
                MessageBox.Show(
                    "R6 Damage Overlay could not be installed." + Environment.NewLine + Environment.NewLine + error.Message,
                    "R6 Damage Overlay Setup",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Error);
            }
            else
            {
                Console.Error.WriteLine(error.ToString());
            }
            return 1;
        }
        finally
        {
            try
            {
                if (Directory.Exists(temp))
                {
                    Directory.Delete(temp, true);
                }
            }
            catch
            {
            }
        }
    }

    private static void Extract(string resourceName, string destination)
    {
        using (var stream = Assembly.GetExecutingAssembly().GetManifestResourceStream(resourceName))
        {
            if (stream == null)
            {
                throw new InvalidOperationException("Missing embedded installer resource: " + resourceName);
            }
            using (var file = File.Create(destination))
            {
                stream.CopyTo(file);
            }
        }
    }

    private static void TrustCertificate(string certPath)
    {
        var certificate = new X509Certificate2(certPath);
        var stores = new[] { StoreName.TrustedPeople, StoreName.Root };
        foreach (var storeName in stores)
        {
            using (var store = new X509Store(storeName, StoreLocation.LocalMachine))
            {
                store.Open(OpenFlags.ReadWrite);
                var exists = false;
                foreach (var existing in store.Certificates)
                {
                    if (string.Equals(existing.Thumbprint, certificate.Thumbprint, StringComparison.OrdinalIgnoreCase))
                    {
                        exists = true;
                        break;
                    }
                }
                if (!exists)
                {
                    store.Add(certificate);
                }
            }
        }
    }

    private static void StopRunningProcesses()
    {
        var names = new[] { "GameBar", "XboxGameBarWidgets", "R6DamageWidget", "statscc-overlay", "statsnt-overlay" };
        foreach (var name in names)
        {
            foreach (var process in Process.GetProcessesByName(name))
            {
                try
                {
                    process.Kill();
                    process.WaitForExit(3000);
                }
                catch
                {
                }
            }
        }
    }
}

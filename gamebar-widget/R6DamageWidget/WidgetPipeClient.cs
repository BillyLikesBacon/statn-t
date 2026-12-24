using System;
using System.IO;
using System.IO.Pipes;
using System.Threading;
using System.Threading.Tasks;

namespace R6DamageWidget
{
    /// <summary>
    /// Newline-delimited JSON client for the headless Rust replay engine.
    /// </summary>
    internal sealed class WidgetPipeClient : IDisposable
    {
        private const string PipeName = "statsnt-overlay";
        private readonly Func<string, Task> _onMessage;
        private readonly Func<Task> _onConnected;
        private readonly Func<Task> _onUnavailable;
        private readonly CancellationTokenSource _cts = new CancellationTokenSource();
        private readonly SemaphoreSlim _writeGate = new SemaphoreSlim(1, 1);
        private NamedPipeClientStream _activePipe;
        private Task _loop;

        public WidgetPipeClient(Func<string, Task> onMessage, Func<Task> onConnected = null, Func<Task> onUnavailable = null)
        {
            _onMessage = onMessage;
            _onConnected = onConnected;
            _onUnavailable = onUnavailable;
        }

        public void Start()
        {
            if (_loop == null)
            {
                _loop = Task.Run(() => ConnectLoopAsync(_cts.Token));
            }
        }

        public async Task SendAsync(string jsonLine)
        {
            var pipe = _activePipe;
            if (pipe == null || !pipe.IsConnected)
            {
                return;
            }

            await _writeGate.WaitAsync();
            try
            {
                if (!pipe.IsConnected)
                {
                    return;
                }
                var bytes = System.Text.Encoding.UTF8.GetBytes(jsonLine + "\n");
                await pipe.WriteAsync(bytes, 0, bytes.Length);
                await pipe.FlushAsync();
            }
            catch (Exception)
            {
                // A disconnected pipe is re-established by ConnectLoopAsync.
            }
            finally
            {
                _writeGate.Release();
            }
        }

        private async Task ConnectLoopAsync(CancellationToken cancellationToken)
        {
            while (!cancellationToken.IsCancellationRequested)
            {
                try
                {
                    using (var pipe = new NamedPipeClientStream(
                        ".",
                        PipeName,
                        PipeDirection.InOut,
                        PipeOptions.Asynchronous))
                    {
                        await pipe.ConnectAsync(2000);
                        _activePipe = pipe;
                        try
                        {
                            if (_onConnected != null)
                            {
                                await _onConnected();
                            }
                            using (var reader = new StreamReader(pipe))
                            {
                                string line;
                                while ((line = await reader.ReadLineAsync()) != null)
                                {
                                    if (string.IsNullOrWhiteSpace(line))
                                    {
                                        continue;
                                    }
                                    await _onMessage(line);
                                }
                            }
                        }
                        finally
                        {
                            _activePipe = null;
                        }
                    }
                }
                catch (Exception)
                {
                    _activePipe = null;
                    if (_onUnavailable != null)
                    {
                        try
                        {
                            await _onUnavailable();
                        }
                        catch (Exception)
                        {
                        }
                    }
                }

                try
                {
                    await Task.Delay(1500, cancellationToken);
                }
                catch (TaskCanceledException)
                {
                    break;
                }
            }
        }

        public bool IsConnected
        {
            get
            {
                var pipe = _activePipe;
                return pipe != null && pipe.IsConnected;
            }
        }

        public void Dispose()
        {
            _cts.Cancel();
            try
            {
                _activePipe?.Dispose();
            }
            catch (Exception)
            {
            }
            _cts.Dispose();
            _writeGate.Dispose();
        }
    }
}

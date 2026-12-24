using Microsoft.Gaming.XboxGameBar;
using Microsoft.UI.Xaml.Controls;
using System;
using System.IO;
using System.Threading.Tasks;
using Windows.ApplicationModel;
using Windows.Data.Json;
using Windows.UI.Core;
using Windows.UI.Xaml;
using Windows.UI.Xaml.Controls;
using Windows.UI.Xaml.Navigation;

namespace R6DamageWidget
{
    public sealed partial class MainPage : Page
    {
        private static readonly TimeSpan AutoShowDuration = TimeSpan.FromSeconds(30);
        private static readonly TimeSpan WatcherLaunchInterval = TimeSpan.FromSeconds(10);

        private XboxGameBarWidget _widget;
        private WidgetPipeClient _pipe;
        private bool _webviewReady;
        private bool _hiddenByHotkey = true;
        private bool _overlayHidden = true;
        private ulong _revealGeneration;
        private DateTime _lastWatcherLaunch = DateTime.MinValue;
        private bool _launchingWatcher;
        private int _contentWidth = 375;
        private int _contentHeight = 360;
        private double _lastWindowWidth;
        private double _lastWindowHeight;

        public MainPage()
        {
            this.InitializeComponent();
            OverlayWebView.Opacity = 0;
            OverlayWebView.IsHitTestVisible = false;
            StatusText.Visibility = Visibility.Collapsed;
            _pipe = new WidgetPipeClient(
                OnEngineMessageAsync,
                OnEngineConnectedAsync,
                OnEngineUnavailableAsync);
            _pipe.Start();
        }

        protected override async void OnNavigatedTo(NavigationEventArgs e)
        {
            _widget = e.Parameter as XboxGameBarWidget;
            if (_widget != null)
            {
                HookWidget();
                ApplyTheme();
                ApplyOpacity();
            }

            ApplyOverlayVisibility(true);
            await InitializeOverlayAsync();
        }

        protected override void OnNavigatedFrom(NavigationEventArgs e)
        {
            _pipe?.Dispose();
            _pipe = null;
            base.OnNavigatedFrom(e);
        }

        public void HandleActivation(XboxGameBarWidgetActivatedEventArgs args)
        {
            // Reserved for future URI/deep-link handling from Game Bar.
        }

        private void HookWidget()
        {
            _widget.RequestedOpacityChanged += Widget_RequestedOpacityChanged;
            _widget.RequestedThemeChanged += Widget_RequestedThemeChanged;
            _widget.VisibleChanged += Widget_VisibleChanged;
            _widget.PinnedChanged += Widget_PinnedChanged;
        }

        private async void Widget_PinnedChanged(XboxGameBarWidget sender, object args)
        {
            await Dispatcher.RunAsync(CoreDispatcherPriority.Normal, () =>
            {
                UpdateStatusText();
            });
        }

        private async void Widget_VisibleChanged(XboxGameBarWidget sender, object args)
        {
            await Dispatcher.RunAsync(CoreDispatcherPriority.Normal, () =>
            {
                UpdateStatusText();
            });
        }

        private async void Widget_RequestedOpacityChanged(XboxGameBarWidget sender, object args)
        {
            await Dispatcher.RunAsync(CoreDispatcherPriority.Normal, ApplyOpacity);
        }

        private async void Widget_RequestedThemeChanged(XboxGameBarWidget sender, object args)
        {
            await Dispatcher.RunAsync(CoreDispatcherPriority.Normal, ApplyTheme);
        }

        private void ApplyTheme()
        {
            this.RequestedTheme = _widget.RequestedTheme;
        }

        private void ApplyOpacity()
        {
            RootPanel.Opacity = _widget.RequestedOpacity;
        }

        private void UpdateStatusText()
        {
            if (_hiddenByHotkey)
            {
                StatusText.Visibility = Visibility.Collapsed;
                return;
            }
            if (_webviewReady)
            {
                StatusText.Visibility = Visibility.Collapsed;
                return;
            }
            StatusText.Visibility = Visibility.Visible;
        }

        private async Task InitializeOverlayAsync()
        {
            try
            {
                await OverlayWebView.EnsureCoreWebView2Async();
                OverlayWebView.CoreWebView2.WebMessageReceived += CoreWebView2_WebMessageReceived;
                OverlayWebView.CoreWebView2.NavigationCompleted += CoreWebView2_NavigationCompleted;
                var frontendRoot = Path.Combine(Package.Current.InstalledLocation.Path, "Frontend");
                OverlayWebView.CoreWebView2.SetVirtualHostNameToFolderMapping(
                    "statsnt.local",
                    frontendRoot,
                    Microsoft.Web.WebView2.Core.CoreWebView2HostResourceAccessKind.Allow);
                OverlayWebView.Source = new Uri("https://statsnt.local/index.html");
            }
            catch (Exception error)
            {
                StatusText.Text = "Overlay load failed: " + error.Message;
                StatusText.Visibility = Visibility.Visible;
            }
        }

        private void CoreWebView2_NavigationCompleted(object sender, Microsoft.Web.WebView2.Core.CoreWebView2NavigationCompletedEventArgs e)
        {
            _webviewReady = e.IsSuccess;
            if (!_webviewReady)
            {
                StatusText.Text = "Overlay navigation failed.";
            }
            UpdateStatusText();
            if (!_overlayHidden)
            {
                _ = ApplyWindowSizeAsync(_contentWidth, _contentHeight);
            }
        }

        private void CoreWebView2_WebMessageReceived(object sender, Microsoft.Web.WebView2.Core.CoreWebView2WebMessageReceivedEventArgs e)
        {
            if (e.TryGetWebMessageAsString() is string json && !string.IsNullOrWhiteSpace(json))
            {
                if (JsonObject.TryParse(json, out JsonObject message)
                    && message.TryGetValue("type", out IJsonValue typeValue)
                    && typeValue.ValueType == JsonValueType.String
                    && typeValue.GetString() == "resize")
                {
                    var width = message.TryGetValue("width", out IJsonValue widthValue)
                        && widthValue.ValueType == JsonValueType.Number
                        ? (int)widthValue.GetNumber()
                        : 375;
                    var height = message.TryGetValue("height", out IJsonValue heightValue)
                        && heightValue.ValueType == JsonValueType.Number
                        ? (int)heightValue.GetNumber()
                        : 0;
                    UpdateContentSize(width, height);
                    return;
                }
                _ = _pipe?.SendAsync(json);
            }
        }

        private void UpdateContentSize(int width, int height)
        {
            var nextWidth = width > 0 ? width : _contentWidth;
            var nextHeight = height > 0 ? height : _contentHeight;
            if (nextWidth == _contentWidth && nextHeight == _contentHeight)
            {
                return;
            }
            _contentWidth = nextWidth;
            _contentHeight = nextHeight;
            if (!_overlayHidden)
            {
                _ = ApplyWindowSizeAsync(_contentWidth, _contentHeight);
            }
        }

        private async Task ApplyWindowSizeAsync(int width, int height)
        {
            if (_widget == null || !_webviewReady)
            {
                return;
            }

            var targetWidth = Math.Min(520, Math.Max(375, width));
            var targetHeight = Math.Min(900, Math.Max(100, height));
            if (Math.Abs(targetWidth - _lastWindowWidth) < 1
                && Math.Abs(targetHeight - _lastWindowHeight) < 1)
            {
                return;
            }
            _lastWindowWidth = targetWidth;
            _lastWindowHeight = targetHeight;

            try
            {
                await _widget.TryResizeWindowAsync(new Windows.Foundation.Size(targetWidth, targetHeight));
            }
            catch (Exception)
            {
            }
        }

        private void ApplyOverlayVisibility(bool hidden)
        {
            _overlayHidden = hidden;
            OverlayWebView.Opacity = hidden ? 0 : 1;
            OverlayWebView.IsHitTestVisible = !hidden;
            if (hidden)
            {
                StatusText.Visibility = Visibility.Collapsed;
            }
            else
            {
                UpdateStatusText();
            }
            _ = ApplyWindowSizeAsync(_contentWidth, _contentHeight);
        }

        private async Task OnEngineUnavailableAsync()
        {
            if (_launchingWatcher
                || DateTime.UtcNow - _lastWatcherLaunch < WatcherLaunchInterval)
            {
                return;
            }
            _launchingWatcher = true;
            _lastWatcherLaunch = DateTime.UtcNow;
            try
            {
                await FullTrustProcessLauncher.LaunchFullTrustProcessForCurrentAppAsync();
            }
            catch (Exception)
            {
                // The watcher may already be running, or launch may be unavailable.
            }
            finally
            {
                _launchingWatcher = false;
            }
        }

        private async Task OnEngineConnectedAsync()
        {
            // The engine may start before or after the page loads, and the
            // page sends frontend_ready only once. Ask the engine for the
            // current state over the pipe each time it connects so the widget
            // leaves INITIALIZING and recovers after a reconnect.
            var pipe = _pipe;
            if (pipe != null)
            {
                await pipe.SendAsync("{\"type\":\"frontend_ready\"}");
            }
        }

        private async Task OnEngineMessageAsync(string line)
        {
            if (!JsonObject.TryParse(line, out JsonObject message))
            {
                return;
            }
            if (!message.TryGetValue("type", out IJsonValue typeValue))
            {
                return;
            }

            var type = typeValue.GetString();
            if (type == "hotkey-toggle")
            {
                _revealGeneration++;
                await Dispatcher.RunAsync(CoreDispatcherPriority.Normal, () =>
                {
                    _hiddenByHotkey = !_hiddenByHotkey;
                    ApplyOverlayVisibility(_hiddenByHotkey);
                });
                return;
            }

            if (type == "round-detected")
            {
                // Do not await the 30 second auto-hide here. The pipe reader
                // loop must stay free so the report and status messages that
                // follow the detection reach the page immediately.
                StartRoundReveal();
                return;
            }

            await Dispatcher.RunAsync(CoreDispatcherPriority.Normal, () =>
            {
                if (_webviewReady && OverlayWebView.CoreWebView2 != null)
                {
                    OverlayWebView.CoreWebView2.PostWebMessageAsString(line);
                }
            });
        }

        private void StartRoundReveal()
        {
            _ = Dispatcher.RunAsync(CoreDispatcherPriority.Normal, () =>
            {
                if (!_hiddenByHotkey)
                {
                    return;
                }
                var generation = ++_revealGeneration;
                ApplyOverlayVisibility(false);
                _ = HideRevealedWidgetAsync(generation);
            });
        }

        private async Task HideRevealedWidgetAsync(ulong generation)
        {
            await Task.Delay(AutoShowDuration);
            await Dispatcher.RunAsync(CoreDispatcherPriority.Normal, () =>
            {
                if (generation != _revealGeneration || !_hiddenByHotkey)
                {
                    return;
                }
                ApplyOverlayVisibility(true);
            });
        }
    }
}

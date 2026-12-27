// SPDX-License-Identifier: MPL-2.0
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows.Forms;
using System.Windows.Forms.VisualStyles;
using Microsoft.Win32;

namespace TeamCraft.Cad.Windows
{
    /// <summary>How the add-in's dialogs look.</summary>
    public sealed class DialogStyle
    {
        /// <summary>Set by the CAD shell to follow the CAD program's theme; <c>null</c> follows Windows.</summary>
        public static bool? PreferDark { get; set; }

        /// <summary>A style; <paramref name="zoom"/> and <paramref name="area"/> are for previews.</summary>
        public DialogStyle(bool dark, float zoom = 1f, Size? area = null)
        {
            Dark = dark;
            Zoom = zoom;
            Area = area;
        }

        /// <summary>The style of this computer.</summary>
        public static DialogStyle Current => new DialogStyle(PreferDark ?? WindowsIsDark());

        /// <summary>Dark colours (not used with a Windows contrast theme).</summary>
        public bool Dark { get; }

        /// <summary>Extra enlargement of text and sizes on top of the display's scaling.</summary>
        public float Zoom { get; }

        /// <summary>The screen to fit into; <c>null</c> for the screen of the owner window.</summary>
        public Size? Area { get; }

        private static bool WindowsIsDark()
        {
            try
            {
                return Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", 1) is int v && v == 0;
            }
            catch (Exception e) when (e is System.Security.SecurityException || e is System.IO.IOException)
            {
                return false;
            }
        }
    }

    /// <summary>
    /// What the dialogs share: colours, scaling, buttons, fitting the screen,
    /// and that nothing is confirmed by a key the user was typing elsewhere.
    /// </summary>
    public abstract class DialogBase : Form
    {
        private readonly Stopwatch shown = new Stopwatch();
        private readonly float scale;
        private readonly bool contrast = SystemInformation.HighContrast;

        /// <summary>A dialog in <paramref name="style"/> with <paramref name="title"/> in its title bar.</summary>
        protected DialogBase(DialogStyle style, string title)
        {
            Style = style;
            Dark = style.Dark && !contrast;
            scale = DeviceDpi / 96f * style.Zoom;
            var basic = SystemFonts.MessageBoxFont ?? SystemFonts.DefaultFont;
            Font = new Font(basic.FontFamily, basic.SizeInPoints * style.Zoom);
            AutoScaleMode = AutoScaleMode.None;
            Text = title;
            AccessibleName = title;
            AccessibleRole = AccessibleRole.Dialog;
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MinimizeBox = false;
            MaximizeBox = false;
            ShowIcon = false;
            ShowInTaskbar = false;
            BackColor = Dark ? Color.FromArgb(32, 32, 32) : SystemColors.Window;
            ForeColor = Dark ? Color.FromArgb(240, 240, 240) : SystemColors.WindowText;
        }

        /// <summary>The style.</summary>
        protected DialogStyle Style { get; }

        /// <summary>Dark colours are in use.</summary>
        protected bool Dark { get; }

        /// <summary>Text of less weight.</summary>
        protected Color Muted => contrast ? SystemColors.WindowText : Dark ? Color.FromArgb(180, 180, 180) : Color.FromArgb(90, 90, 90);

        /// <summary>Text about something that gets lost.</summary>
        protected Color Danger => contrast ? SystemColors.WindowText : Dark ? Color.FromArgb(255, 153, 164) : Color.FromArgb(168, 0, 0);

        /// <summary>Lines and button borders.</summary>
        protected Color Edge => contrast ? SystemColors.WindowText : Dark ? Color.FromArgb(96, 96, 96) : Color.FromArgb(196, 196, 196);

        private Color Accent => contrast ? SystemColors.Highlight : Dark ? Color.FromArgb(96, 180, 255) : Color.FromArgb(0, 95, 184);

        /// <summary>A length given at 100 % scaling, in pixels.</summary>
        protected int Px(int at96) => (int)Math.Round(at96 * scale);

        /// <summary>The room a dialog may take.</summary>
        protected Size Room(IWin32Window? owner)
        {
            var area = Style.Area ?? (owner != null && owner.Handle != IntPtr.Zero ? Screen.FromHandle(owner.Handle) : Screen.FromPoint(Cursor.Position)).WorkingArea.Size;
            return new Size(area.Width - Px(16), area.Height - Px(16));
        }

        /// <summary>A label that wraps at <paramref name="width"/> and is as high as its text.</summary>
        protected Label Line(string text, int width, Font? font = null, Color? color = null)
        {
            var label = new Label { Text = text, UseMnemonic = false, UseCompatibleTextRendering = false, AutoSize = true, MaximumSize = new Size(width, 0), Margin = Padding.Empty, Font = font ?? Font };
            if (color != null)
            {
                label.ForeColor = color.Value;
            }
            label.Size = label.GetPreferredSize(new Size(width, 0));
            return label;
        }

        /// <summary>A button; the <paramref name="primary"/> one is filled.</summary>
        protected Button Push(string text, bool primary = false)
        {
            var b = new Button
            {
                Text = text,
                UseCompatibleTextRendering = false,
                AccessibleName = text.Replace("&", ""),
                AutoSize = true,
                AutoSizeMode = AutoSizeMode.GrowAndShrink,
                MinimumSize = new Size(Px(96), Px(32)),
                Padding = new Padding(Px(8), 0, Px(8), 0),
                Margin = new Padding(Px(8), 0, 0, 0),
            };
            if (contrast)
            {
                b.FlatStyle = FlatStyle.System;
                return b;
            }
            b.FlatStyle = FlatStyle.Flat;
            b.BackColor = primary ? Accent : Dark ? Color.FromArgb(55, 55, 55) : Color.FromArgb(246, 246, 246);
            b.ForeColor = primary ? (Dark ? Color.Black : Color.White) : ForeColor;
            void Border() => b.FlatAppearance.BorderColor = !b.Enabled ? Edge : b.Focused ? (primary ? ForeColor : Accent) : primary ? Accent : Edge;
            b.FlatAppearance.BorderSize = Math.Max(1, Px(1));
            Border();
            b.GotFocus += (_, _) => { b.FlatAppearance.BorderSize = Math.Max(2, Px(2)); Border(); };
            b.LostFocus += (_, _) => { b.FlatAppearance.BorderSize = Math.Max(1, Px(1)); Border(); };
            b.EnabledChanged += (_, _) =>
            {
                b.BackColor = b.Enabled && primary ? Accent : Dark ? Color.FromArgb(55, 55, 55) : Color.FromArgb(246, 246, 246);
                Border();
            };
            return b;
        }

        /// <summary>A row of buttons, right-aligned, the last one given rightmost; wraps on a narrow screen.</summary>
        protected FlowLayoutPanel ButtonRow(int width, params Button[] buttons)
        {
            var row = new FlowLayoutPanel { Font = Font, FlowDirection = FlowDirection.RightToLeft, WrapContents = true, Width = width, Margin = Padding.Empty };
            for (var i = buttons.Length - 1; i >= 0; i--)
            {
                buttons[i].TabIndex = i;
                buttons[i].Margin = new Padding(Px(8), Px(4), 0, 0);
                row.Controls.Add(buttons[i]);
            }
            row.Height = row.GetPreferredSize(new Size(width, 0)).Height;
            return row;
        }

        /// <inheritdoc/>
        protected override void OnControlAdded(ControlEventArgs e)
        {
            base.OnControlAdded(e);
            if (e.Control != null)
            {
                DrawLikeMeasured(e.Control);
            }
        }

        // Inside the CAD program nobody turns compatible text rendering off:
        // controls would draw with GDI+, wider than TextRenderer (GDI)
        // measures, and lose the end of their text. Every control of a dialog,
        // also one added later, draws with GDI.
        private void DrawLikeMeasured(Control control)
        {
            switch (control)
            {
                case Label label:
                    label.UseCompatibleTextRendering = false;
                    break;
                case ButtonBase button:
                    button.UseCompatibleTextRendering = false;
                    ReadableWhenDisabled(button);
                    break;
                case CheckedListBox list:
                    list.UseCompatibleTextRendering = false;
                    break;
                case GroupBox group:
                    group.UseCompatibleTextRendering = false;
                    break;
            }
            foreach (Control child in control.Controls)
            {
                DrawLikeMeasured(child);
            }
            control.ControlAdded += (_, e) =>
            {
                if (e.Control != null)
                {
                    DrawLikeMeasured(e.Control);
                }
            };
        }

        // Windows draws the text of a disabled control almost black, also on a
        // dark background: paint it again in a grey one can read
        private void ReadableWhenDisabled(ButtonBase control)
        {
            // only the plain ones: a control that draws itself does it right
            var type = control.GetType();
            if (!Dark || contrast || (type != typeof(Button) && type != typeof(RadioButton) && type != typeof(CheckBox)))
            {
                return;
            }
            control.Paint += (_, e) =>
            {
                try
                {
                        if (control.Enabled || control.Text.Length == 0)
                        {
                            return;
                        }
                        var area = control.ClientRectangle;
                        var flags = TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine
                            | (ShowKeyboardCues ? TextFormatFlags.Default : TextFormatFlags.HidePrefix);
                        var back = control.BackColor;
                        if (control is Button)
                        {
                            area.Inflate(-Px(3), -Px(3));
                            flags |= TextFormatFlags.HorizontalCenter;
                        }
                        else
                        {
                            // right of the circle or box
                            var glyph = RadioButtonRenderer.GetGlyphSize(e.Graphics, RadioButtonState.UncheckedDisabled).Width + Px(3);
                            area = new Rectangle(glyph, 0, area.Width - glyph, area.Height);
                            back = control.Parent?.BackColor ?? back;
                        }
                        using (var brush = new SolidBrush(back))
                        {
                            e.Graphics.FillRectangle(brush, area);
                        }
                        TextRenderer.DrawText(e.Graphics, control.Text, control.Font, area, Color.FromArgb(160, 160, 160), back, flags);
                }
#pragma warning disable CA1031 // nothing may escape into the CAD program's message loop
                catch (Exception error)
                {
                    Log.Error("disabled text", error);
                }
#pragma warning restore CA1031
            };
        }

        /// <inheritdoc/>
        protected override void OnShown(EventArgs e)
        {
            base.OnShown(e);
            shown.Restart();
        }

        /// <inheritdoc/>
        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            if (Dark)
            {
                var on = 1;
                // 20: DWMWA_USE_IMMERSIVE_DARK_MODE (the title bar)
                _ = DwmSetWindowAttribute(Handle, 20, ref on, sizeof(int));
            }
        }

        /// <summary>Gives a scrolling control dark scroll bars.</summary>
        protected void DarkScroll(Control control)
        {
            if (!Dark)
            {
                return;
            }
            Darken(control);
            // a grid's scroll bars are controls of their own
            if (control is DataGridView)
            {
                foreach (Control child in control.Controls)
                {
                    if (child is ScrollBar)
                    {
                        Darken(child);
                    }
                }
                control.ControlAdded += (_, e) =>
                {
                    if (e.Control is ScrollBar bar)
                    {
                        Darken(bar);
                    }
                };
            }
        }

        private static void Darken(Control control)
        {
            control.HandleCreated += (_, _) => _ = SetWindowTheme(control.Handle, "DarkMode_Explorer", null);
            if (control.IsHandleCreated)
            {
                _ = SetWindowTheme(control.Handle, "DarkMode_Explorer", null);
            }
        }

        /// <inheritdoc/>
        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            var key = keyData & Keys.KeyCode;
            // bit 30 of a key-down: the key was down before
            var repeated = (msg.LParam.ToInt64() & (1L << 30)) != 0;
            if ((key == Keys.Enter || key == Keys.Space) && DialogRules.KeyIgnored(shown.Elapsed, repeated))
            {
                return true;
            }
            return base.ProcessCmdKey(ref msg, keyData);
        }

        /// <inheritdoc/>
        protected override bool ProcessDialogChar(char charCode)
        {
            // a letter typed for the CAD program presses no button: Alt is needed
            if ((ModifierKeys & Keys.Alt) == 0 || shown.Elapsed < DialogRules.KeyGuard)
            {
                return false;
            }
            return base.ProcessDialogChar(charCode);
        }

        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);

        [DllImport("uxtheme.dll", CharSet = CharSet.Unicode)]
        private static extern int SetWindowTheme(IntPtr hwnd, string app, string? ids);
    }
}

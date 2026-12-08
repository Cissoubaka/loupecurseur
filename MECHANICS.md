# LoupeCurseur — mechanics sheet

Original: `D:\statgraph\LoupeCurseur.exe` (Visual Basic 6, native code, 24 KB, product name "ZoomCurseur",
description "Utilisation de StretchBlt", comment "Permet d'effectuer un zoom de la zone balayée par le pointeur de la souris").

## Window (form data in the .exe, file offsets 0x12e4–0x1850, plus a live run)
| Item | Value | Source |
|---|---|---|
| Title | "Zoom du Curseur" | form data 0x12ee |
| Client area | 3300 × 1950 twips = 220 × 130 px | form data 0x1769; live UI read (picture box 220×130) |
| Border | fixed dialog: close button only, not resizable | live UI read |
| Position | centred on the screen (847,460 on 1920×1080) | live UI read |
| Always on top | SetWindowPos(hWnd, HWND_TOPMOST, 0,0,0,0, 0x53) | Form_Load 0x4028c0 |
| Zoom area | picture box "Zoom", resized to the form's client size, pixel scale mode, sunken 3D border (2 px) | Form_Resize 0x402980; form data 0x17e7 |
| "+" button (Command5) | at (0,0), 10×16 px | form data 0x17a6 (150×240 twips) |
| "−" button (Command6) | at (9,−3), 13×19 px | form data 0x1782 (135,−45,195,285 twips) |
| Marker (Command1) | tiny 5×13 px button inside the zoom area at (89,64) — **removed in the rebuild at the person's request** | form data 0x180a |
| Shape1 | covered by the zoom area, never visible | form data 0x1843 |

## Zoom factor (kept in the form's Tag text)
| Rule | Value | Source |
|---|---|---|
| Starting zoom | 5 | form data 0x175f (Tag = "5") |
| "+" | step 1; step becomes 0 if zoom < 0 (constant 0.0 at 0x4010b8) → no upper limit | Command5_Click 0x402490 |
| "−" | step 1; step becomes 0 if zoom < 2 (constant 2.0 at 0x4010d0) → minimum 1 | Command6_Click 0x4026b0 |

## Functions read (Ghidra pseudocode, Deep mode)
| Address | Role | Evidence |
|---|---|---|
| 0x4028c0 | Form_Load: `SetWindowPos(Form1.hWnd [vtable 0x58], -1, 0,0,0,0, 0x53)`, then calls Form_Resize (vtable 0x704) | ev_24b9099e… |
| 0x402980 | Form_Resize: `Zoom.Width = Form1.ScaleWidth` (0x100 → 0x84), `Zoom.Height = Form1.ScaleHeight` (0x108 → 0x8c) | ev_4e1524a0… |
| 0x402490 | Command5_Click "+": `v = 1; If Val(Tag) < 0.0 [0x4010b8] Then v = 0; Tag = Tag + v` | ev_36008634… |
| 0x4026b0 | Command6_Click "−": `v = 1; If Val(Tag) < 2.0 [0x4010d0] Then v = 0; Tag = Tag - v` | ev_5b1ba60d… |
| 0x402b10 | Timer1_Timer: GetCursorPos + StretchBlt (below) | ev_fd506d58… |
| 0x401dc8 | stub → user32 `GetCursorPos` (descriptor 0x401db0, name at 0x401da0) | ev_0d911041… |
| 0x401e10 | stub → user32 `SetWindowPos` (descriptor 0x401df8, name at 0x401de8) | ev_3090634c… |
| 0x401e60 | stub → gdi32 `StretchBlt` (descriptor 0x401e48, name at 0x401e3c) | ev_d6643139… |

## Refresh (Timer1_Timer 0x402b10)
Timer1 interval 1 ms (form data 0x17d1; Windows actually ticks about every 15 ms → ~64 per second).
Each tick:
1. `GetCursorPos` → PX, PY (screen pixels).
2. `StretchBlt(Zoom.hDC, 0, 0, Zoom.ScaleWidth, Zoom.ScaleHeight, Form1.hDC,
   PX − (Zoom.ScaleWidth/(2z) + Form1.Left/15),
   PY − (Zoom.ScaleHeight/(2z) + Form1.Top/15 + 23),
   Zoom.Width/z, Zoom.Height/z, SRCCOPY)`
   - 15 = twips per pixel (float constant 0x401108), 23 = title bar + border height guess (double constant 0x401100).
   - So the source rectangle is 1/z of the zoom area, centred on the pointer, and stretched to fill it.

## The bug and the fix
The original reads the pixels from **its own window's drawing surface** (Form1.hDC) at positions outside the
window. That trick worked on Windows 95–XP, where a window's DC read straight from the screen. Since Vista the
desktop compositor gives each window its own surface, so those reads return nothing and the zoom area stays
grey (confirmed in a live run of the original). The rebuild reads from the **whole screen** with screen
coordinates instead, so the "+ Form position + 23 px" correction is no longer needed:

- source size = Zoom.Width / z × Zoom.Height / z (outer 220 × 130 px), rounded like VB's `__vbaFpI4` (halves to even), at least 1 px
- source left/top = PX − Zoom.ScaleWidth / (2z), PY − Zoom.ScaleHeight / (2z) (inner 216 × 126 px), same rounding
- drawn into the inner area (ScaleWidth × ScaleHeight) with nearest-neighbour stretching, like StretchBlt's default mode
- dropped on purpose: `+ Form1.Left/15` and `+ Form1.Top/15 + 23` (15 = twips per pixel at 0x401108, 23 at 0x401100);
  they only turned screen coordinates into form coordinates, which the screen read no longer needs

Added at the person's request: the mouse pointer is drawn into the copied area (GetCursorInfo +
DrawIconEx, hot spot on the pointer position) before it is magnified, so the zoom shows exactly which pixel
the pointer is on. The original never showed it (a screen copy doesn't include the pointer).

The original's slight off-centre (it mixes Width and ScaleWidth) is kept. The rebuild is DPI aware, so the
sizes above are multiplied by the screen scale and real screen pixels are zoomed on high-DPI screens.

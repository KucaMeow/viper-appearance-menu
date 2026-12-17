// Modern wide Appearance Studio screen (`src/screen.gfx`):
// - 680 px translucent dark glass panel with left accent bar & live scrollbar thumb
// - Interactive single-row graphical slider bars (`kind == "s"`): track, vanilla 0 tick,
//   colored fill bar from 0 to thumb, crisp thumb handle, and right-aligned value readout
// - Dedicated `wr_cursor(x, y, on)` overlay cursor at 60 FPS
//
// CRITICAL (GTA VI Scaleform GFx AVM2):
// Uses ONLY the exact AS3 primitives proven rock-solid in stock Appearance Menu (`79506a6`):
// `beginFill` + `drawRect` + `endFill`, `beginGradientFill`, 2-arg `lineStyle` + `moveTo`/`lineTo`,
// and `TextField.{x, y, width, height, text, textColor}`.
// ZERO `drawRoundRect`, ZERO `drawCircle`, ZERO `setTextFormat`, ZERO `textWidth`,
// ZERO `Std.parseFloat` / `Std.parseInt`!
//
// Build: build.sh (needs Haxe 4 and Python 3); the result is ../src/screen.gfx.

import flash.display.GradientType;
import flash.display.Shape;
import flash.display.Sprite;
import flash.geom.Matrix;
import flash.text.Font;
import flash.text.TextField;
import flash.text.TextFormat;
import flash.text.TextFormatAlign;

@:font("DejaVuSans.ttf", " -~ -ÿ…‹›")
class TextFont extends Font {}

@:font("DejaVuSans-Bold.ttf", " -~ -ÿ…‹›")
class TextFontBold extends Font {}

class View extends Sprite {
	// Stage pixels (1920x1080) — mirrored in `src/studio_mouse.rs::PanelLayout`.
	static inline var X = 56.0;
	static inline var W = 680.0;
	static inline var ROWS = 10;
	static inline var ROW_H = 58.0;
	static inline var LIST_Y = 172.0;

	// Slider row geometry inside a 680 px row:
	//   label: 340 px  (X + 16 .. X + 356)
	//   track: 210 px  (X + 364 .. X + 574)
	//   value:  88 px  (X + 584 .. X + 672)
	static inline var LABEL_X = 72.0;        // X + 16
	static inline var SLIDER_LABEL_W = 340.0;
	static inline var TRACK_X = 420.0;       // X + 364
	static inline var TRACK_W = 210.0;
	static inline var VALUE_X = 640.0;       // X + 584
	static inline var VALUE_W = 88.0;

	var bg:Shape;
	var cursor:Shape;
	var title:TextField;
	var sub:TextField;
	var counter:TextField;
	var labels:Array<TextField> = [];
	var details:Array<TextField> = [];
	var styleName:TextField;
	var styleHead:TextField;
	var styleCount:TextField;
	var about:TextField;
	var hints:TextField;
	var bold:String;
	var regular:String;

	public function new() {
		super();
		Font.registerFont(TextFont);
		Font.registerFont(TextFontBold);
		regular = new TextFont().fontName;
		bold = new TextFontBold().fontName;

		bg = new Shape();
		addChild(bg);

		title = text(bold, 34, 0xFFFFFF, TextFormatAlign.LEFT);
		sub = text(regular, 19, 0xA8B8D4, TextFormatAlign.LEFT);
		counter = text(bold, 19, 0xA8B8D4, TextFormatAlign.RIGHT);

		for (i in 0...ROWS) {
			labels.push(text(regular, 20, 0xFFFFFF, TextFormatAlign.LEFT));
			details.push(text(bold, 17, 0xD0DCF2, TextFormatAlign.RIGHT));
		}

		styleHead = text(regular, 18, 0xA8B8D4, TextFormatAlign.LEFT);
		styleCount = text(bold, 18, 0xA8B8D4, TextFormatAlign.RIGHT);
		styleName = text(bold, 24, 0xFFFFFF, TextFormatAlign.CENTER);

		about = text(regular, 18, 0xE6ECF8, TextFormatAlign.LEFT);
		about.wordWrap = true;
		about.multiline = true;

		hints = text(regular, 17, 0xC6D4EC, TextFormatAlign.RIGHT);
		hints.wordWrap = true;
		hints.multiline = true;

		// Crisp pure-rect pointer crosshair/diamond (zero drawCircle!).
		cursor = new Shape();
		cursor.graphics.beginFill(0x0A1020, 0.95);
		cursor.graphics.drawRect(-8, -8, 16, 16);
		cursor.graphics.endFill();
		cursor.graphics.beginFill(0xFFFFFF, 0.98);
		cursor.graphics.drawRect(-6, -6, 12, 12);
		cursor.graphics.endFill();
		cursor.graphics.beginFill(0x2D8CFF, 1.0);
		cursor.graphics.drawRect(-3, -3, 6, 6);
		cursor.graphics.endFill();
		cursor.visible = false;
		addChild(cursor);

		visible = false;
	}

	function text(font:String, size:Int, color:Int, align:TextFormatAlign):TextField {
		var t = new TextField();
		t.embedFonts = true;
		t.selectable = false;
		t.defaultTextFormat = new TextFormat(font, size, color, null, null, null, null, null, align);
		addChild(t);
		return t;
	}

	function place(t:TextField, x:Float, y:Float, w:Float, h:Float, s:String, ?color:Int) {
		t.x = x;
		t.y = y;
		t.width = w;
		t.height = h;
		t.text = s == null ? "" : s;
		if (color != null) t.textColor = color;
	}

	function rect(x:Float, y:Float, w:Float, h:Float, color:Int, alpha:Float) {
		if (w <= 0 || h <= 0) return;
		bg.graphics.beginFill(color, alpha);
		bg.graphics.drawRect(x, y, w, h);
		bg.graphics.endFill();
	}

	function fade(x:Float, y:Float, w:Float, h:Float, color:Int, from:Float, to:Float, down:Bool) {
		var m = new Matrix();
		m.createGradientBox(w, h, down ? Math.PI / 2 : 0, x, y);
		bg.graphics.beginGradientFill(GradientType.LINEAR, [color, color], [from, to], [0, 255], m);
		bg.graphics.drawRect(x, y, w, h);
		bg.graphics.endFill();
	}

	// Pure ASCII unit-interval float parser (`"0.5000"` -> `0.5`) — zero Std.parseFloat!
	static function parseUnit(s:String, fallback:Float):Float {
		if (s == null || s.length == 0) return fallback;
		var intPart = 0.0;
		var fracPart = 0.0;
		var fracDiv = 1.0;
		var inFrac = false;
		var neg = false;
		var anyDigit = false;
		for (i in 0...s.length) {
			var c = s.charCodeAt(i);
			if (i == 0 && c == 45) {
				neg = true;
			} else if (c == 46) {
				inFrac = true;
			} else if (c >= 48 && c <= 57) {
				anyDigit = true;
				var d = c - 48;
				if (inFrac) {
					fracDiv *= 10.0;
					fracPart += d / fracDiv;
				} else {
					intPart = intPart * 10.0 + d;
				}
			}
		}
		if (!anyDigit) return fallback;
		var v = intPart + fracPart;
		if (neg) v = -v;
		if (v < 0.0) return 0.0;
		if (v > 1.0) return 1.0;
		return v;
	}

	// Pure ASCII non-negative int parser (`"12"` -> `12`) — zero Std.parseInt!
	static function parsePosInt(s:String):Int {
		if (s == null || s.length == 0) return -1;
		var v = 0;
		var any = false;
		for (i in 0...s.length) {
			var c = s.charCodeAt(i);
			if (c >= 48 && c <= 57) {
				any = true;
				v = v * 10 + (c - 48);
			} else if (any) {
				break;
			}
		}
		return any ? v : -1;
	}

	/**
	 * - `scale`: stage pixels per pixel of the 1920x1080 layout.
	 * - `rows`: one line each:
	 *     - normal row: `label \t detail \t worn("1"|"0"|"on"|"off")`
	 *     - slider row: `label \t valueText \t s \t norm01 \t zeroNorm01`
	 * - `style`: `name \t count` ("2/5"), or "" for a piece with one style.
	 */
	@:keep public function wr_set(scale:Float, titleText:String, subText:String, search:String, counterText:String, rows:String, highlighted:Int,
			style:String, aboutText:String, hintText:String):Bool {
		scaleX = scaleY = (scale > 0.05 && scale < 10.0) ? scale : 1.0;
		bg.graphics.clear();

		// Soft cinematic left & bottom vignettes so character on right stays bright.
		fade(0, 0, 980, 1080, 0x090D1C, 0.78, 0.0, false);
		fade(0, 910, 1920, 170, 0x070A14, 0.0, 0.88, true);

		// Main translucent dark glass card around the 680 px studio panel (pure drawRect!).
		var hasStyle = style != null && style != "";
		var panelBottom = hasStyle ? 884.0 : 776.0;
		var panelX = X - 20.0;
		var panelY = 38.0;
		var panelW = W + 44.0;
		var panelH = panelBottom - panelY;
		rect(panelX - 1, panelY - 1, panelW + 2, panelH + 2, 0xFFFFFF, 0.16);
		rect(panelX, panelY, panelW, panelH, 0x0B1020, 0.90);
		// Crisp top-left accent bar.
		rect(panelX, panelY + 14, 4, 96, 0x3B9BFF, 0.98);

		// Header: title + subtitle/search + counter.
		place(title, X, 52, W - 8, 48, titleText, 0xFFFFFF);
		var found = search != null && search != "";
		place(sub, X, 106, W - 138, 30, found ? "Search: " + search + "_" : subText, found ? 0x67B8FF : 0xA8B8D4);
		place(counter, X + W - 130, 106, 130, 30, counterText, 0xA8B8D4);
		rect(X, 148, W, 2, 0x3B9BFF, 0.55);

		var lines = rows == null || rows == "" ? [] : rows.split("\n");
		var y = LIST_Y;
		for (i in 0...ROWS) {
			var on = i < lines.length;
			labels[i].visible = on;
			details[i].visible = on;
			if (!on) continue;

			var f = lines[i].split("\t");
			var hi = i == highlighted;
			var isSlider = f.length >= 5 && f[2] == "s";

			if (hi) {
				rect(X, y, W, ROW_H - 5, 0xEDF3FF, 0.96);
				rect(X, y + 4, 5, ROW_H - 13, 0x1E78FF, 1.0);
			} else {
				rect(X, y, W, ROW_H - 5, 0x151D34, 0.52);
				rect(X + 10, y + ROW_H - 4, W - 20, 1, 0xFFFFFF, 0.10);
			}

			var labelColor = hi ? 0x0E1526 : 0xF4F7FF;
			var detailColor = hi ? 0x263450 : 0xB8C7E2;

			if (isSlider) {
				var valText = f.length > 1 ? f[1] : "";
				var norm = parseUnit(f[3], 0.5);
				var zeroNorm = parseUnit(f[4], 0.5);

				place(labels[i], LABEL_X, y + 14, SLIDER_LABEL_W, 34, f[0], labelColor);

				// Slider track
				var cy = y + (ROW_H - 5) * 0.5;
				rect(TRACK_X, cy - 4.0, TRACK_W, 8.0, hi ? 0xC4D2E8 : 0x25304C, 0.98);

				// Vanilla 0 origin tick mark
				var zeroX = TRACK_X + zeroNorm * TRACK_W;
				rect(zeroX - 1.0, cy - 10.0, 2.0, 20.0, hi ? 0x6A7A98 : 0x7A8CAE, 0.90);

				// Colored fill bar from vanilla 0 to current thumb
				var thumbX = TRACK_X + norm * TRACK_W;
				var fillL = thumbX < zeroX ? thumbX : zeroX;
				var fillW = thumbX < zeroX ? (zeroX - thumbX) : (thumbX - zeroX);
				if (fillW >= 1.0) {
					rect(fillL, cy - 4.0, fillW, 8.0, hi ? 0x1E78FF : 0x4EA6FF, 0.98);
				}

				// Crisp thumb handle (pure drawRect — zero drawCircle!)
				var hw = hi ? 9.0 : 7.0;
				var hh = hi ? 11.0 : 9.0;
				rect(thumbX - hw - 1.5, cy - hh - 1.5, (hw + 1.5) * 2.0, (hh + 1.5) * 2.0, hi ? 0x0D1B38 : 0x10182C, 0.98);
				rect(thumbX - hw, cy - hh, hw * 2.0, hh * 2.0, hi ? 0x1E78FF : 0xEAF2FF, 1.0);
				if (hi) {
					rect(thumbX - 3.0, cy - 4.0, 6.0, 8.0, 0xFFFFFF, 1.0);
				}

				// Crisp right-aligned value readout
				place(details[i], VALUE_X, y + 16, VALUE_W, 30, valText, hi ? 0x0E3A8A : 0x8EC5FF);
			} else {
				var detailText = f.length > 1 ? f[1] : "";
				var tag = f.length > 2 ? f[2] : "";
				var isWorn = tag == "1";
				var isOn = tag == "on";
				var isOff = tag == "off";
				var labelW = (isWorn || isOn || isOff) ? (W - 210.0) : (W - 186.0);

				place(labels[i], LABEL_X, y + 14, labelW, 34, f[0], labelColor);

				if (isOn || isOff) {
					var pillColor = isOn ? (hi ? 0x178044 : 0x26A85C) : (hi ? 0x8C99B2 : 0x2A3550);
					rect(X + W - 78, y + 13, 64, 28, pillColor, 0.96);
					place(details[i], X + W - 82, y + 16, 64, 26, isOn ? "ON" : "OFF", 0xFFFFFF);
				} else {
					var detailRight = isWorn ? (X + W - 46) : (X + W - 16);
					place(details[i], detailRight - 148, y + 16, 148, 30, detailText, detailColor);
					if (isWorn) {
						bg.graphics.lineStyle(4, hi ? 0x16783E : 0x6DE69A);
						bg.graphics.moveTo(X + W - 34, y + 27);
						bg.graphics.lineTo(X + W - 26, y + 36);
						bg.graphics.lineTo(X + W - 12, y + 17);
						bg.graphics.lineStyle();
					}
				}
			}
			y += ROW_H;
		}

		if (lines.length == 0) {
			labels[0].visible = true;
			place(labels[0], LABEL_X, LIST_Y + 14, W - 32, 36, "Nothing found", 0xB8C7E2);
		}

		// Live scrollbar thumb parsed from `counterText` ("pos/total") when total > ROWS.
		if (counterText != null) {
			var slash = counterText.indexOf("/");
			if (slash > 0) {
				var pos = parsePosInt(counterText.substr(0, slash));
				var total = parsePosInt(counterText.substr(slash + 1));
				if (pos > 0 && total > ROWS) {
					var sbX = X + W + 10.0;
					var sbY = LIST_Y;
					var sbH = ROWS * ROW_H - 6.0;
					rect(sbX, sbY, 6.0, sbH, 0xFFFFFF, 0.16);
					var frac = ROWS / total;
					var thumbH = sbH * frac;
					if (thumbH < 36.0) thumbH = 36.0;
					var maxPos = total - 1;
					var t = maxPos > 0 ? (pos - 1) / maxPos : 0.0;
					if (t < 0.0) t = 0.0;
					if (t > 1.0) t = 1.0;
					var thumbY = sbY + t * (sbH - thumbH);
					rect(sbX, thumbY, 6.0, thumbH, 0x4EA6FF, 0.92);
				}
			}
		}

		styleHead.visible = hasStyle;
		styleName.visible = hasStyle;
		styleCount.visible = hasStyle;
		if (hasStyle) {
			var f = style.split("\t");
			var sy = LIST_Y + ROWS * ROW_H + 14.0;
			rect(X, sy, W, 96, 0x0A0E1B, 0.78);
			place(styleHead, X + 16, sy + 10, 200, 28, "Style", 0xA8B8D4);
			place(styleCount, X + W - 136, sy + 10, 120, 28, f.length > 1 ? f[1] : "", 0xA8B8D4);
			place(styleName, X + 16, sy + 46, W - 32, 38, "‹   " + f[0] + "   ›", 0xFFFFFF);
		}

		// Footer bar: wrapped multi-line description + right-aligned hotkey hints.
		rect(X, 948, 1920 - 2 * X, 2, 0xFFFFFF, 0.28);
		place(about, X, 960, 1020, 104, aboutText, 0xE8EEF8);
		place(hints, 1920 - X - 760, 962, 760, 96, hintText, 0xC6D4EC);

		visible = true;
		return true;
	}

	@:keep public function wr_cursor(x:Float, y:Float, on:Bool):Bool {
		cursor.visible = on && visible;
		if (on) {
			cursor.x = x;
			cursor.y = y;
		}
		return true;
	}

	@:keep public function wr_hide():Bool {
		visible = false;
		cursor.visible = false;
		return true;
	}
}

class Screen {
	static function main() {
		var v = new View();
		var root:Dynamic = flash.Lib.current;
		root.addChild(v);
		root.wr_set = v.wr_set;
		root.wr_hide = v.wr_hide;
		root.wr_cursor = v.wr_cursor;
		#if preview
		v.wr_set(1, "FACE SCULPTOR: JAW & CHIN", "Face Sculptor › Lucia", "", "2/8",
			"Jaw Scale\t+1.2 mm\ts\t0.6200\t0.5000\nJaw Width\t0.0 mm\ts\t0.5000\t0.5000\nChin Forward\t-0.8 mm\ts\t0.3800\t0.5000\nUncapped\t\ton",
			0, "", "Scales the jawline contour on Lucia's LOD0 head mesh.", "D-Pad Tap: +-1  |  Hold: Scroll  |  Shift/LT Fine  |  X Reset");
		#end
	}
}

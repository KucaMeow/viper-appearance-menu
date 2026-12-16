// Modern wide Appearance Studio screen (`src/screen.gfx`):
// - 680 px translucent glass panel with left accent bar & live scrollbar thumb
// - Auto-downscaling non-truncating labels (22pt -> 17pt + clean ellipsis)
// - Interactive single-row graphical slider bars (`kind == "s"`): track, vanilla 0 tick,
//   colored fill bar from 0 to thumb, circular handle, and crisp numeric value badge
// - Dedicated `wr_cursor(x, y, on)` overlay dot for silky 60 FPS mouse interaction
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

		title = text(bold, 36, 0xFFFFFF, TextFormatAlign.LEFT);
		sub = text(regular, 19, 0xA8B8D4, TextFormatAlign.LEFT);
		counter = text(bold, 19, 0xA8B8D4, TextFormatAlign.RIGHT);

		for (i in 0...ROWS) {
			labels.push(text(regular, 22, 0xFFFFFF, TextFormatAlign.LEFT));
			details.push(text(bold, 18, 0xD0DCF2, TextFormatAlign.RIGHT));
		}

		styleHead = text(regular, 18, 0xA8B8D4, TextFormatAlign.LEFT);
		styleCount = text(bold, 18, 0xA8B8D4, TextFormatAlign.RIGHT);
		styleName = text(bold, 24, 0xFFFFFF, TextFormatAlign.CENTER);

		about = text(regular, 18, 0xE6ECF8, TextFormatAlign.LEFT);
		about.wordWrap = true;
		about.multiline = true;

		hints = text(regular, 18, 0xC6D4EC, TextFormatAlign.RIGHT);
		hints.wordWrap = true;
		hints.multiline = true;

		cursor = new Shape();
		try {
			cursor.graphics.lineStyle(2.5, 0x0A1020, 0.95);
			cursor.graphics.beginFill(0xFFFFFF, 0.98);
			cursor.graphics.drawCircle(0, 0, 7.5);
			cursor.graphics.endFill();
			cursor.graphics.lineStyle();
			cursor.graphics.beginFill(0x2D8CFF, 1.0);
			cursor.graphics.drawCircle(0, 0, 3.0);
			cursor.graphics.endFill();
		} catch (_:Dynamic) {
			cursor.graphics.beginFill(0xFFFFFF, 0.98);
			cursor.graphics.drawRect(-6, -6, 12, 12);
			cursor.graphics.endFill();
		}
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
		t.text = s;
		if (color != null) t.textColor = color;
	}

	// Auto-downscales font size from `maxSize` down to `minSize` so long labels never truncate,
	// falling back to a clean "…" ellipsis only if still wider at `minSize`.
	// IMPORTANT (Scaleform GFx AS3): NEVER call `t.setTextFormat(fmt)` before `t.text = s` or on
	// an empty string — GFx throws an AS3 RangeError on empty `TextField.setTextFormat`!
	function placeFit(t:TextField, font:String, maxSize:Int, minSize:Int, align:TextFormatAlign,
			x:Float, y:Float, w:Float, h:Float, s:String, color:Int) {
		var txt = s == null ? "" : s;
		t.x = x;
		t.y = y;
		t.width = w;
		t.height = h;
		var sz = maxSize;
		var fmt = new TextFormat(font, sz, color, null, null, null, null, null, align);
		t.defaultTextFormat = fmt;
		t.text = txt;
		if (txt.length > 0) {
			t.setTextFormat(fmt);
			while (sz > minSize && t.textWidth > w - 8) {
				sz -= 1;
				fmt.size = sz;
				t.defaultTextFormat = fmt;
				t.setTextFormat(fmt);
			}
			if (t.textWidth > w - 8 && txt.length > 4) {
				var lo = 1;
				var hi = txt.length;
				while (lo < hi) {
					var mid = (lo + hi + 1) >> 1;
					t.text = txt.substr(0, mid) + "…";
					t.setTextFormat(fmt);
					if (t.textWidth <= w - 8) {
						lo = mid;
					} else {
						hi = mid - 1;
					}
				}
				t.text = txt.substr(0, lo) + "…";
				t.setTextFormat(fmt);
			}
		}
		// Vertically center slightly when shrunk.
		t.y = y + (maxSize - sz) * 0.45;
	}

	function rect(x:Float, y:Float, w:Float, h:Float, color:Int, alpha:Float) {
		bg.graphics.beginFill(color, alpha);
		bg.graphics.drawRect(x, y, w, h);
		bg.graphics.endFill();
	}

	function roundRect(x:Float, y:Float, w:Float, h:Float, r:Float, color:Int, alpha:Float) {
		bg.graphics.beginFill(color, alpha);
		try {
			bg.graphics.drawRoundRect(x, y, w, h, r, r);
		} catch (_:Dynamic) {
			bg.graphics.drawRect(x, y, w, h);
		}
		bg.graphics.endFill();
	}

	function fade(x:Float, y:Float, w:Float, h:Float, color:Int, from:Float, to:Float, down:Bool) {
		var m = new Matrix();
		m.createGradientBox(w, h, down ? Math.PI / 2 : 0, x, y);
		bg.graphics.beginGradientFill(GradientType.LINEAR, [color, color], [from, to], [0, 255], m);
		bg.graphics.drawRect(x, y, w, h);
		bg.graphics.endFill();
	}

	static function parseClamp01(s:String, fallback:Float):Float {
		var v = Std.parseFloat(s);
		if (Math.isNaN(v)) return fallback;
		if (v < 0.0) return 0.0;
		if (v > 1.0) return 1.0;
		return v;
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
		try {
			return wr_set_inner(scale, titleText, subText, search, counterText, rows, highlighted, style, aboutText, hintText);
		} catch (_:Dynamic) {
			visible = true;
			return true;
		}
	}

	function wr_set_inner(scale:Float, titleText:String, subText:String, search:String, counterText:String, rows:String, highlighted:Int,
			style:String, aboutText:String, hintText:String):Bool {
		scaleX = scaleY = scale;
		bg.graphics.clear();

		// Soft cinematic left & bottom vignettes so character on right stays bright.
		fade(0, 0, 980, 1080, 0x090D1C, 0.72, 0.0, false);
		fade(0, 910, 1920, 170, 0x070A14, 0.0, 0.88, true);

		// Main translucent glass card around the studio panel.
		var hasStyle = style != null && style != "";
		var panelBottom = hasStyle ? 884.0 : 776.0;
		var panelX = X - 20.0;
		var panelY = 38.0;
		var panelW = W + 44.0;
		var panelH = panelBottom - panelY;
		bg.graphics.lineStyle(1.5, 0xFFFFFF, 0.16);
		roundRect(panelX, panelY, panelW, panelH, 16, 0x0B1020, 0.88);
		bg.graphics.lineStyle();
		// Crisp top-left accent bar.
		roundRect(panelX, panelY + 14, 4, 96, 4, 0x3B9BFF, 0.95);

		// Header: breadcrumb title + subtitle/search + counter.
		placeFit(title, bold, 34, 24, TextFormatAlign.LEFT, X, 52, W - 8, 48, titleText, 0xFFFFFF);
		var found = search != null && search != "";
		placeFit(sub, regular, 19, 15, TextFormatAlign.LEFT, X, 106, W - 138, 30, found ? "Search: " + search + "_" : subText, found ? 0x67B8FF : 0xA8B8D4);
		place(counter, X + W - 130, 106, 130, 30, counterText, 0xA8B8D4);
		rect(X, 148, W, 2, 0x3B9BFF, 0.45);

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
				roundRect(X, y, W, ROW_H - 5, 10, 0xEDF3FF, 0.96);
				roundRect(X, y + 6, 4, ROW_H - 17, 4, 0x1E78FF, 1.0);
			} else {
				roundRect(X, y, W, ROW_H - 5, 8, 0x151D34, 0.45);
				rect(X + 10, y + ROW_H - 4, W - 20, 1, 0xFFFFFF, 0.08);
			}

			var labelColor = hi ? 0x0E1526 : 0xF4F7FF;
			var detailColor = hi ? 0x263450 : 0xB8C7E2;

			if (isSlider) {
				var valText = f.length > 1 ? f[1] : "";
				var norm = parseClamp01(f[3], 0.5);
				var zeroNorm = parseClamp01(f[4], 0.5);

				placeFit(labels[i], hi ? bold : regular, 21, 17, TextFormatAlign.LEFT,
					LABEL_X, y + 13, SLIDER_LABEL_W, 34, f[0], labelColor);

				// Slider track
				var cy = y + (ROW_H - 5) * 0.5;
				roundRect(TRACK_X, cy - 4.0, TRACK_W, 8.0, 8.0, hi ? 0xC4D2E8 : 0x25304C, 0.98);

				// Vanilla 0 origin tick mark
				var zeroX = TRACK_X + zeroNorm * TRACK_W;
				rect(zeroX - 1.0, cy - 9.0, 2.0, 18.0, hi ? 0x6A7A98 : 0x7A8CAE, 0.85);

				// Colored fill bar from vanilla 0 to current thumb
				var thumbX = TRACK_X + norm * TRACK_W;
				var fillL = thumbX < zeroX ? thumbX : zeroX;
				var fillW = Math.abs(thumbX - zeroX);
				if (fillW >= 1.0) {
					roundRect(fillL, cy - 4.0, fillW, 8.0, 6.0, hi ? 0x1E78FF : 0x4EA6FF, 0.98);
				}

				// Circular thumb handle
				var rOuter = hi ? 9.5 : 7.5;
				bg.graphics.lineStyle(2.0, hi ? 0x0D1B38 : 0x10182C, 0.95);
				bg.graphics.beginFill(hi ? 0x1E78FF : 0xEAF2FF, 1.0);
				bg.graphics.drawCircle(thumbX, cy, rOuter);
				bg.graphics.endFill();
				bg.graphics.lineStyle();
				if (hi) {
					bg.graphics.beginFill(0xFFFFFF, 1.0);
					bg.graphics.drawCircle(thumbX, cy, 3.2);
					bg.graphics.endFill();
				}

				// Crisp right-aligned value readout badge
				placeFit(details[i], bold, 18, 14, TextFormatAlign.RIGHT,
					VALUE_X, y + 15, VALUE_W, 30, valText, hi ? 0x0E3A8A : 0x8EC5FF);
			} else {
				var detailText = f.length > 1 ? f[1] : "";
				var tag = f.length > 2 ? f[2] : "";
				var isWorn = tag == "1";
				var isOn = tag == "on";
				var isOff = tag == "off";
				var labelW = (isWorn || isOn || isOff) ? (W - 210.0) : (W - 186.0);

				placeFit(labels[i], hi ? bold : regular, 22, 17, TextFormatAlign.LEFT,
					LABEL_X, y + 12, labelW, 34, f[0], labelColor);

				if (isOn || isOff) {
					var pillColor = isOn ? (hi ? 0x178044 : 0x26A85C) : (hi ? 0x8C99B2 : 0x2A3550);
					roundRect(X + W - 78, y + 13, 64, 28, 14, pillColor, 0.95);
					placeFit(details[i], bold, 16, 13, TextFormatAlign.CENTER,
						X + W - 78, y + 16, 64, 24, isOn ? "ON" : "OFF", 0xFFFFFF);
				} else {
					var detailRight = isWorn ? (X + W - 46) : (X + W - 16);
					placeFit(details[i], regular, 18, 14, TextFormatAlign.RIGHT,
						detailRight - 148, y + 15, 148, 30, detailText, detailColor);
					if (isWorn) {
						bg.graphics.lineStyle(3.5, hi ? 0x16783E : 0x6DE69A);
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
			placeFit(labels[0], regular, 22, 17, TextFormatAlign.LEFT, LABEL_X, LIST_Y + 12, W - 32, 36, "Nothing found", 0xB8C7E2);
		}

		// Live scrollbar thumb parsed from `counterText` ("pos/total") when total > ROWS.
		if (counterText != null && counterText.indexOf("/") > 0) {
			var parts = counterText.split("/");
			var pos = Std.parseInt(parts[0]);
			var total = Std.parseInt(parts[1]);
			if (pos != null && total != null && total > ROWS) {
				var sbX = X + W + 10.0;
				var sbY = LIST_Y;
				var sbH = ROWS * ROW_H - 6.0;
				roundRect(sbX, sbY, 5.0, sbH, 4.0, 0xFFFFFF, 0.14);
				var frac = ROWS / total;
				var thumbH = sbH * frac;
				if (thumbH < 36.0) thumbH = 36.0;
				var maxPos = total - 1;
				var t = maxPos > 0 ? (pos - 1) / maxPos : 0.0;
				if (t < 0.0) t = 0.0;
				if (t > 1.0) t = 1.0;
				var thumbY = sbY + t * (sbH - thumbH);
				roundRect(sbX, thumbY, 5.0, thumbH, 4.0, 0x4EA6FF, 0.90);
			}
		}

		styleHead.visible = hasStyle;
		styleName.visible = hasStyle;
		styleCount.visible = hasStyle;
		if (hasStyle) {
			var f = style.split("\t");
			var sy = LIST_Y + ROWS * ROW_H + 14.0;
			roundRect(X, sy, W, 96, 10, 0x0A0E1B, 0.72);
			place(styleHead, X + 16, sy + 10, 200, 28, "Style", 0xA8B8D4);
			place(styleCount, X + W - 136, sy + 10, 120, 28, f.length > 1 ? f[1] : "", 0xA8B8D4);
			placeFit(styleName, bold, 24, 17, TextFormatAlign.CENTER, X + 16, sy + 46, W - 32, 38, "‹   " + f[0] + "   ›", 0xFFFFFF);
		}

		// Footer bar: wrapped multi-line description + right-aligned hotkey hints.
		rect(X, 948, 1920 - 2 * X, 1.5, 0xFFFFFF, 0.24);
		place(about, X, 960, 1020, 104, aboutText, 0xE8EEF8);
		place(hints, 1920 - X - 760, 962, 760, 96, hintText, 0xC6D4EC);

		visible = true;
		return true;
	}

	@:keep public function wr_cursor(x:Float, y:Float, on:Bool):Bool {
		try {
			cursor.visible = on && visible;
			if (on) {
				cursor.x = x;
				cursor.y = y;
			}
		} catch (_:Dynamic) {}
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
		v.wr_set(1, "JAW & CHIN", "Face Sculptor  ›  Lucia", "", "2/8",
			"Jaw Scale\t+1.5 mm\ts\t0.62\t0.50\nJaw Width\t-0.8 mm\ts\t0.38\t0.50\nChin Forward\t0.0 mm\ts\t0.50\t0.50",
			1, "", "Controls lower jawline breadth without affecting teeth.", "L/R or Drag: Scrub  Shift/LT: Fine  R-Click/X: Reset  B: Back");
		#end
	}
}

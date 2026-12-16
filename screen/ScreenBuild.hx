import haxe.macro.Context;
import haxe.macro.Expr;

/** Gives the movie's root (Haxe's boot clip) the fields the mod calls: `wr_set`, `wr_hide`, `wr_cursor`. */
class ScreenBuild {
	public static macro function rootFields():Array<Field> {
		var fields = Context.getBuildFields();
		for (name in ["wr_set", "wr_hide", "wr_cursor"])
			fields.push({name: name, access: [APublic], kind: FVar(macro :Dynamic), pos: Context.currentPos()});
		return fields;
	}
}

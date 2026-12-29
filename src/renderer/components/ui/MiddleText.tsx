/** Shorter names keep a plain cut at the end: there is no middle worth saving. */
const SHORT = 12;
/** Letters at the end that stay. */
const END = 8;

/**
 * A file or folder name. When the space is too short it loses its middle, not its end ("my_long…name.txt"),
 * so names that start alike stay apart and the extension stays readable. In full whenever it fits.
 */
export function MiddleText({ text }: { text: string }) {
  const chars = Array.from(text);
  if (chars.length <= SHORT) {
    return (
      <span className="ui-mid">
        <span className="ui-mid-start">{text}</span>
      </span>
    );
  }
  const cut = chars.length - Math.min(END, Math.floor(chars.length / 2));
  return (
    <span className="ui-mid">
      <span className="ui-mid-start" aria-hidden>
        {chars.slice(0, cut).join('')}
      </span>
      <span className="ui-mid-end" aria-hidden>
        {chars.slice(cut).join('')}
      </span>
      <span className="sr-only">{text}</span>
    </span>
  );
}

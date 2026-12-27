export interface StatFormat {
  readonly fmt: string;
  readonly pc?: boolean;
  readonly mod?: boolean;
}

export interface FormattedStat {
  readonly value: string;
  readonly overCap?: string;
}

const SPEC = /^(\+?)(\d*)(?:\.(\d*))?([df])(.*)$/;
const EXACT_DIGITS = 100;

function truncateInteger(value: number): string {
  return String(Math.trunc(value) || 0);
}

function fixedHalfEven(value: number, precision: number): string {
  const sign = value < 0 || Object.is(value, -0) ? "-" : "";
  const magnitude = Math.abs(value);
  const exact = magnitude.toFixed(EXACT_DIGITS);
  const point = exact.indexOf(".");
  const rest = exact.slice(point + 1 + precision);
  const tie = rest.startsWith("5") && /^0*$/.test(rest.slice(1));
  let digits = magnitude.toFixed(precision);
  if (tie) {
    const down = exact.slice(0, precision === 0 ? point : point + 1 + precision);
    const last = Number(down.at(-1));
    if (last % 2 === 0) digits = down;
  }
  return `${sign}${digits}`;
}

export function groupThousands(number: string): string {
  const match = /^([+-]?)(\d+)(.*)$/.exec(number);
  if (match === null) return number;
  const [, sign = "", integer = "", rest = ""] = match;
  return `${sign}${integer.replace(/\B(?=(\d{3})+$)/g, ",")}${rest}`;
}

export function printf(fmt: string, value: number): string {
  const spec = SPEC.exec(fmt);
  if (spec === null) throw new Error(`unsupported stat format ${fmt}`);
  const [, plus = "", , precision, conversion, literal = ""] = spec;
  const body =
    conversion === "d"
      ? truncateInteger(value)
      : fixedHalfEven(value, precision === undefined || precision === "" ? 0 : Number(precision));
  const signed = plus === "+" && !body.startsWith("-") ? `+${body}` : body;
  return `${signed}${literal.replaceAll("%%", "%")}`;
}

const LUA_NUMBER_DIGITS = 14;

export function luaToString(value: number): string {
  return String(Number(value.toPrecision(LUA_NUMBER_DIGITS)));
}

export function formatStat(
  format: StatFormat,
  value: number,
  overCap?: number,
): FormattedStat | undefined {
  if (!Number.isFinite(value)) return undefined;
  const scaled = value * (format.pc === true || format.mod === true ? 100 : 1);
  const shown = format.mod === true ? scaled - 100 : scaled;
  const text = groupThousands(printf(format.fmt, shown));
  if (overCap === undefined || !(overCap > 0)) return { value: text };
  return { value: text, overCap: `(+${truncateInteger(overCap)}%)` };
}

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
const MIN_FIXED_EXPONENT = -4;
const EXACT_LIMIT = 1e21;

interface Significant {
  readonly digits: string;
  readonly exponent: number;
}

function roundHalfEven(significant: string, exponent: number): Significant {
  const head = significant.slice(0, LUA_NUMBER_DIGITS).padEnd(LUA_NUMBER_DIGITS, "0");
  const rest = significant.slice(LUA_NUMBER_DIGITS);
  const odd = Number(head.at(-1)) % 2 === 1;
  const first = rest.charAt(0);
  const up = first > "5" || (first === "5" && (/[1-9]/.test(rest.slice(1)) || odd));
  if (!up) return { digits: head, exponent };
  const carried = String(BigInt(head) + 1n);
  return carried.length > LUA_NUMBER_DIGITS
    ? { digits: carried.slice(0, LUA_NUMBER_DIGITS), exponent: exponent + 1 }
    : { digits: carried, exponent };
}

function significantDigits(magnitude: number): Significant {
  if (magnitude >= EXACT_LIMIT) {
    const [mantissa = "", power = "0"] = magnitude.toExponential(LUA_NUMBER_DIGITS - 1).split("e");
    return { digits: mantissa.replace(".", ""), exponent: Number(power) };
  }
  const [integer = "", fraction = ""] = magnitude.toFixed(EXACT_DIGITS).split(".");
  if (integer !== "0") return roundHalfEven(integer + fraction, integer.length - 1);
  const leading = fraction.search(/[1-9]/);
  return roundHalfEven(fraction.slice(leading), -leading - 1);
}

function trimZeros(integer: string, fraction: string): string {
  const kept = fraction.replace(/0+$/, "");
  return kept === "" ? integer : `${integer}.${kept}`;
}

export function luaToString(value: number): string {
  const sign = value < 0 || Object.is(value, -0) ? "-" : "";
  const magnitude = Math.abs(value);
  if (magnitude === 0) return `${sign}0`;
  const { digits, exponent } = significantDigits(magnitude);
  if (exponent < MIN_FIXED_EXPONENT || exponent >= LUA_NUMBER_DIGITS) {
    const power = String(Math.abs(exponent)).padStart(2, "0");
    return `${sign}${trimZeros(digits.slice(0, 1), digits.slice(1))}e${exponent < 0 ? "-" : "+"}${power}`;
  }
  if (exponent < 0) return `${sign}${trimZeros("0", "0".repeat(-exponent - 1) + digits)}`;
  return `${sign}${trimZeros(digits.slice(0, exponent + 1), digits.slice(exponent + 1))}`;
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

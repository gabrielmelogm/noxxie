import { useState, type KeyboardEvent, type PointerEvent } from "react";
import type { AdminSignups } from "@noxxie/shared";
import { formatNumber, useT } from "@/i18n";
import { admin } from "@/locales/admin";
import styles from "./SignupsChart.module.css";

/** Running total of a list of counts per day. */
export function runningTotal(daily: number[]) {
  let total = 0;
  return daily.map(count => total += count);
}

/** Round values from zero to at least `max`, for the axis. */
export function axisTicks(max: number, count = 4) {
  const rough = Math.max(max, 1) / count;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = Math.max(1, [1, 2, 5, 10].map(n => n * power).find(value => value >= rough)!);
  return Array.from({ length: Math.ceil(Math.max(max, 1) / step) + 1 }, (_, index) => index * step);
}

/** New accounts added up day by day: this month (solid) over the one before (dashed). */
export function SignupsChart({ signups, current, previous }: {
  signups: AdminSignups;
  /** Names of the two months. */
  current: string; previous: string;
}) {
  const t = useT(admin);
  /** The day under the pointer or picked with the keyboard. */
  const [day, setDay] = useState<number | null>(null);
  const now = runningTotal(signups.currentDaily);
  const before = runningTotal(signups.previousDaily);
  const [year, month] = signups.month.split("-").map(Number);
  const days = Math.max(new Date(year, month, 0).getDate(), before.length, now.length);
  const ticks = axisTicks(Math.max(now.at(-1) ?? 0, before.at(-1) ?? 0));
  const top = ticks[ticks.length - 1];
  const x = (value: number) => ((value - 1) / (days - 1)) * 100;
  const y = (value: number) => 100 - (value / top) * 100;
  const path = (values: number[]) => values.map((value, index) => `${index ? "L" : "M"}${x(index + 1)},${y(value)}`).join("");

  function onPointerMove(event: PointerEvent<HTMLDivElement>) {
    const box = event.currentTarget.getBoundingClientRect();
    if (!box.width) return;
    const value = Math.round(((event.clientX - box.left) / box.width) * (days - 1)) + 1;
    setDay(Math.min(days, Math.max(1, value)));
  }
  function onKeyDown(event: KeyboardEvent) {
    const from = day ?? Math.max(now.length, 1);
    const next = event.key === "ArrowRight" ? from + 1 : event.key === "ArrowLeft" ? from - 1 : event.key === "Home" ? 1 : event.key === "End" ? days : null;
    if (next === null) return;
    event.preventDefault();
    setDay(Math.min(days, Math.max(1, next)));
  }

  const dot = (values: number[], at: number, className: string) => values[at - 1] !== undefined
    && <span className={`${styles.dot} ${className}`} style={{ left: `${x(at)}%`, top: `${y(values[at - 1])}%` }} />;
  const cell = (value: number | undefined) => value === undefined ? "–" : formatNumber(value);

  return <div className={styles.chart}>
    <ul className={styles.legend}>
      <li><span className={styles.keyCurrent} aria-hidden="true" />{current}</li>
      <li><span className={styles.keyPrevious} aria-hidden="true" />{previous}</li>
    </ul>
    <div className={styles.frame}>
      <div className={styles.axis} aria-hidden="true">{ticks.map(tick => <span key={tick} style={{ top: `${y(tick)}%` }}>{formatNumber(tick)}</span>)}</div>
      <div className={styles.plot} tabIndex={0} role="group"
        aria-label={t("chartLabel", { current, previous, currentTotal: now.at(-1) ?? 0, previousTotal: before.at(-1) ?? 0 })}
        onPointerMove={onPointerMove} onPointerDown={onPointerMove} onPointerLeave={() => setDay(null)} onKeyDown={onKeyDown} onBlur={() => setDay(null)}>
        {ticks.map(tick => <span key={tick} className={styles.grid} style={{ top: `${y(tick)}%` }} />)}
        <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
          <path className={styles.previous} d={path(before)} vectorEffect="non-scaling-stroke" />
          <path className={styles.current} d={path(now)} vectorEffect="non-scaling-stroke" />
        </svg>
        {day === null ? dot(now, now.length, styles.dotCurrent) : <>
          <span className={styles.crosshair} style={{ left: `${x(day)}%` }} />
          {dot(before, day, styles.dotPrevious)}{dot(now, day, styles.dotCurrent)}
        </>}
        <div className={styles.tooltipArea} role="status">
          {day !== null && <div className={`${styles.tooltip} ${x(day) > 50 ? styles.left : ""}`} style={{ left: `${x(day)}%` }}>
            <small>{t("chartDay", { day })}</small>
            <span><i className={styles.keyCurrent} aria-hidden="true" /><strong>{cell(now[day - 1])}</strong> {current}</span>
            <span><i className={styles.keyPrevious} aria-hidden="true" /><strong>{cell(before[day - 1])}</strong> {previous}</span>
          </div>}
        </div>
      </div>
      <div className={styles.days} aria-hidden="true">{[1, 5, 10, 15, 20, 25, days].map(value => <span key={value} style={{ left: `${x(value)}%` }}>{value}</span>)}</div>
    </div>
    <details className={styles.table}>
      <summary>{t("chartTable")}</summary>
      <div tabIndex={0} role="group" aria-label={t("chartHelp")}><table>
        <thead><tr><th scope="col">{t("columnDay")}</th><th scope="col">{current}</th><th scope="col">{previous}</th></tr></thead>
        <tbody>{Array.from({ length: days }, (_, index) => <tr key={index}><th scope="row">{index + 1}</th><td>{cell(now[index])}</td><td>{cell(before[index])}</td></tr>)}</tbody>
      </table></div>
    </details>
  </div>;
}

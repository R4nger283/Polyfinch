import { CircleCheck, CircleHelp, CircleX, TriangleAlert, X } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { Command, PrintReport } from '../../session';
import { Hint } from '../components/Hint';
import { ValueField } from '../components/ValueField';
import { PrintCheckIcon } from '../icons';
import {
  formatNumber,
  lengthIn,
  metresPer,
  pickLengthUnit,
  type LengthUnit,
} from '../i18n/numbers';
import { JobProgress } from '../jobs/JobProgress';
import { PLATE_SIDES, THINNEST_WALLS } from '../state/settings';
import { useUi } from '../state/store';
import { tools, type ToolContext } from '../tools/registry';
import { attempt, runTool } from '../tools/runTool';
import { showNext, usePrintCheck, watchPrint } from './printCheck';
import { repairName, roughly, rowsOf, verdictOf, type PrintRow, type RowState } from './rows';

const stateIcons = {
  fine: CircleCheck,
  problem: CircleX,
  warning: TriangleAlert,
  unknown: CircleHelp,
};
const verdictStates = { ready: 'fine', look: 'warning', notYet: 'problem' } as const;

function StateIcon({ state, size = 18 }: { state: RowState; size?: number }) {
  const Icon = stateIcons[state];
  const color = { fine: 'text-accent', unknown: 'text-soft' }[state as 'fine'] ?? 'text-mark';
  return <Icon size={size} aria-hidden className={`mt-0.5 shrink-0 ${color}`} />;
}

/** Whether the model can be printed in 3D as it is, where it cannot, and what helps. */
export function PrintPanel({ context }: { context: ToolContext }) {
  const { session, viewport } = context;
  const { t } = useTranslation();
  const { found, progress } = usePrintCheck();
  const panel = useRef<HTMLElement>(null);
  const title = useId();
  useEffect(() => watchPrint(session, viewport), [session, viewport]);
  useEffect(() => {
    // The menu that it was chosen from closes first.
    const frame = requestAnimationFrame(() => {
      panel.current?.scrollIntoView({ block: 'nearest' });
      panel.current?.focus();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, []);
  const close = () => {
    useUi.getState().checkPrint(false);
  };
  const repair = (command: Command, withKeys: boolean) => {
    const column = panel.current?.parentElement;
    const place = column?.scrollTop ?? 0;
    attempt(() => {
      session.execute(command);
      // Otherwise a small model would be left in a view that was made for a large one.
      if (command.name === 'object.resizeWhole') viewport.showAll();
    });
    requestAnimationFrame(() => {
      // An effect that is new opens its settings further down, but this is not what is wanted now.
      if (column) column.scrollTop = place;
      // The button that was pressed will be gone.
      if (withKeys) panel.current?.focus({ preventScroll: true });
    });
  };
  return (
    <section
      ref={panel}
      tabIndex={-1}
      aria-labelledby={title}
      data-tutorial-id="panel.printCheck"
      onKeyDown={(event) => {
        // In a field it only brings the old number back.
        if (event.key !== 'Escape' || event.target instanceof HTMLInputElement) return;
        event.stopPropagation();
        close();
      }}
      className="rounded-xl bg-panel outline-none"
    >
      <div className="flex items-center gap-2 pr-1 pl-3">
        <PrintCheckIcon size={18} aria-hidden className="shrink-0 text-soft" />
        <h2 id={title} className="flex min-h-10 grow items-center text-body font-semibold">
          {t('tool.printCheck.name')}
        </h2>
        <Hint title={t('print.close')}>
          <button
            type="button"
            aria-label={t('print.close')}
            data-tutorial-id="print.close"
            onClick={close}
            className="icon-button"
          >
            <X size={18} aria-hidden />
          </button>
        </Hint>
      </div>
      {/* Its place is always there, so that nothing jumps when it comes and goes. */}
      <div className="h-2 px-3">{progress && <JobProgress part={progress.part} />}</div>
      <div className="flex flex-col gap-2 px-3 pb-3 text-body">
        {found === null && (
          <p role="status" className="text-soft">
            {t('print.checking')}
          </p>
        )}
        {(found === 'empty' || found === 'failed') && (
          <p role="status" data-tutorial-id="print.nothing" className="text-soft">
            {t(`print.${found}`)}
          </p>
        )}
        {found !== null && typeof found !== 'string' && (
          <Report {...{ context, repair }} report={found.report} />
        )}
        <Printer />
      </div>
    </section>
  );
}

interface ReportProps {
  context: ToolContext;
  report: PrintReport;
  repair: (command: Command, withKeys: boolean) => void;
}

const exportFile = tools.find(({ id }) => id === 'exportFile');

function Report({ context, report, repair }: ReportProps) {
  const { t } = useTranslation();
  const rows = rowsOf(report);
  const verdict = verdictOf(rows);
  // One step at a time: only the button that helps next stands out.
  const next = rows.find(({ finding }) => finding && finding.repairs.length > 0)?.flaw;
  return (
    <>
      <p
        role="status"
        data-tutorial-id="print.verdict"
        data-verdict={verdict}
        className="flex gap-2 font-semibold"
      >
        <StateIcon state={verdictStates[verdict]} />
        {t(`print.verdict.${verdict}`)}
      </p>
      <ul className="flex flex-col gap-2 border-t border-line pt-2">
        {rows.map((row) => (
          <Row key={row.flaw} {...{ context, report, repair, row }} isNext={row.flaw === next} />
        ))}
      </ul>
      {exportFile && (
        <button
          type="button"
          data-tutorial-id="print.export"
          onClick={() => {
            runTool(exportFile, context);
          }}
          className={`button ${verdict === 'ready' ? 'button-main' : ''}`}
        >
          {t('print.export')}
        </button>
      )}
    </>
  );
}

function Row(props: ReportProps & { row: PrintRow; isNext: boolean }) {
  const { context, report, repair, row, isNext } = props;
  const { flaw, state, finding } = row;
  const { t } = useTranslation();
  const { language, lengthUnit, printPlate, printThinnest } = useUi((it) => it.settings);
  const isStale = usePrintCheck((it) => it.isStale);
  const shown = usePrintCheck((it) => (it.shown?.flaw === flaw ? it.shown.place : null));

  const sides = (size: readonly number[], unit: LengthUnit) => {
    const digits = unit === 'm' ? 2 : 1;
    // Never shown smaller than it is: it may be a hair too large.
    const rounded = size.map((side) => {
      const steps = (side / metresPer(unit)) * 10 ** digits;
      return Math.ceil(steps - 1e-3) / 10 ** digits;
    });
    return `${rounded.map((side) => formatNumber(side, language, digits)).join(' × ')} ${unit}`;
  };
  const thinnest = roughly(report.thinnest ?? 0);
  const facts = {
    tooLarge: sides(report.size, pickLengthUnit(Math.max(...report.size), lengthUnit)),
    thin: thinnest > 0 ? t('print.thinnest', { thinnest }) : null,
  };
  const plateUnit = pickLengthUnit(Math.max(...printPlate), lengthUnit);
  const values = {
    tooLarge: { size: sides(report.size, plateUnit), plate: sides(printPlate, plateUnit) },
    thin: { thinnest, limit: printThinnest },
  };
  const fact = state === 'fine' ? facts[flaw as 'thin'] : null;
  const count = finding?.places.length ?? 0;
  const isLast = shown === count - 1;
  return (
    <li data-tutorial-id={`print.${flaw}`} data-state={state} className="flex gap-2">
      <StateIcon state={state} />
      <div className="flex min-w-0 grow flex-col gap-1.5">
        <div className="flex flex-wrap items-baseline justify-between gap-x-2">
          <span className={finding ? 'font-medium' : ''}>
            {finding
              ? t(`print.found.${flaw}`, { count: finding.count })
              : state === 'unknown'
                ? t(`print.unknown.${flaw as 'thin' | 'hanging'}`)
                : t(`print.fine.${flaw}`)}
          </span>
          {fact && <span className="text-small text-soft tabular-nums">{fact}</span>}
        </div>
        {finding && (
          <>
            <p className="text-small text-soft">
              {t(`print.help.${flaw}`, { ...values[flaw as 'thin'] })}
            </p>
            <div className="flex flex-wrap items-center gap-1.5">
              {count > 0 && (
                <button
                  type="button"
                  aria-pressed={shown !== null}
                  disabled={isStale}
                  data-tutorial-id={`print.${flaw}.show`}
                  onClick={() => {
                    showNext(context.viewport, finding);
                  }}
                  className="button min-h-8 px-3 text-small"
                >
                  {t(shown === null ? 'print.show' : isLast ? 'print.hide' : 'print.next')}
                </button>
              )}
              {shown !== null && count > 1 && (
                <span role="status" className="text-small text-soft tabular-nums">
                  {t('print.place', { place: shown + 1, count })}
                </span>
              )}
              {finding.repairs.map((command, index) => {
                const name = repairName(command);
                return (
                  name && (
                    <button
                      key={name}
                      type="button"
                      disabled={isStale}
                      data-tutorial-id={`print.repair.${name}`}
                      onClick={({ detail }) => {
                        repair(command, detail === 0);
                      }}
                      className={`button min-h-8 px-3 text-small ${isNext && index === 0 ? 'button-main' : ''}`}
                    >
                      {t(`print.repair.${name}`)}
                    </button>
                  )
                );
              })}
            </div>
          </>
        )}
      </div>
    </li>
  );
}

const axes = [
  { axis: 0, name: 'object.width', id: 'width' },
  { axis: 1, name: 'object.depth', id: 'depth' },
  { axis: 2, name: 'object.height', id: 'height' },
] as const;

const within = (value: number, { smallest, largest }: typeof PLATE_SIDES) =>
  Math.min(Math.max(value, smallest), largest);

/** What the user prints with: rarely changed, but wrong for many at first. */
function Printer() {
  const { t } = useTranslation();
  const { language, lengthUnit, level, printPlate, printThinnest } = useUi((it) => it.settings);
  const changeSettings = useUi((it) => it.changeSettings);
  const [isOpen, setOpen] = useState(false);
  const fields = useId();
  const unit = pickLengthUnit(Math.max(...printPlate), lengthUnit);
  const quantity = lengthIn(unit, language);
  const wall = lengthIn(lengthUnit === 'auto' ? 'mm' : lengthUnit, language);
  const plate = `${printPlate.map((side) => quantity.format(side)).join(' × ')} ${unit}`;
  return (
    <div className="border-t border-line pt-1 text-small">
      <div className="flex items-center justify-between gap-2">
        <span className="text-soft">{t('print.plate.now', { plate })}</span>
        <button
          type="button"
          aria-expanded={isOpen}
          aria-controls={fields}
          data-tutorial-id="print.plate"
          onClick={() => {
            setOpen(!isOpen);
          }}
          className="min-h-8 rounded-lg px-2 font-medium whitespace-nowrap text-accent hover:bg-raised"
        >
          {t(isOpen ? 'print.plate.done' : 'print.plate.change')}
        </button>
      </div>
      <div id={fields} hidden={!isOpen}>
        <div className="grid grid-cols-3 gap-1.5">
          {axes.map(({ axis, name, id }) => (
            <div key={id} className="min-w-0">
              <span aria-hidden className="text-soft">
                {t(name)}
              </span>
              <ValueField
                label={`${t('print.plate.label')}: ${t(name)}`}
                value={printPlate[axis]}
                quantity={quantity}
                onChange={(side) => {
                  const next: [number, number, number] = [...printPlate];
                  next[axis] = within(side, PLATE_SIDES);
                  changeSettings({ printPlate: next });
                }}
                tutorialId={`print.plate.${id}`}
              />
            </div>
          ))}
        </div>
        {level === 'advanced' && (
          <div className="mt-1.5 flex items-center justify-between gap-2">
            <span aria-hidden className="text-soft">
              {t('print.thinnestAllowed')} ({wall.unit})
            </span>
            <span className="w-20">
              <ValueField
                label={t('print.thinnestAllowed')}
                value={printThinnest}
                quantity={wall}
                onChange={(limit) => {
                  changeSettings({ printThinnest: within(limit, THINNEST_WALLS) });
                }}
                tutorialId="print.thinnest"
              />
            </span>
          </div>
        )}
      </div>
    </div>
  );
}

import { ArrowLeft } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { platform } from '../../platform';
import { Dialog } from '../components/Dialog';
import { matchesSearch } from '../i18n/search';
import { useUi } from '../state/store';

/** What is in `licences.json`. */
interface Licences {
  packages: LicensedPackage[];
  texts: string[];
}
interface LicensedPackage {
  name: string;
  version: string;
  kind: string;
  licence: string;
  /** Where its source code is; some licences want that to be said. */
  source: string;
  /** Place in `texts`. */
  text: number;
  /** The package has no licence file, so this is the general text of what it names. */
  isStandard?: boolean;
}

const kinds = ['font', 'interface', 'program'] as const;

/** Everything by others that is part of the program, each with the text of its licence. */
export function LicencesDialog() {
  const { t } = useTranslation();
  const openDialog = useUi((state) => state.openDialog);
  const licences = useLicences();
  const [chosen, setChosen] = useState<LicensedPackage | null>(null);
  return (
    <Dialog
      tutorialId="dialog.licences"
      title={chosen ? `${chosen.name} ${chosen.version}` : t('licences.title')}
      description={chosen ? chosen.licence : t('licences.description')}
      onClose={() => {
        openDialog(null);
      }}
      onEscape={() => {
        setChosen(null);
        return !chosen;
      }}
      wide
      actions={
        <button
          type="button"
          data-tutorial-id="licences.back"
          onClick={() => {
            if (chosen) setChosen(null);
            else openDialog('about');
          }}
          className="button flex items-center gap-2"
        >
          <ArrowLeft size={16} aria-hidden />
          {t('licences.back')}
        </button>
      }
    >
      {licences === 'failed' && <p role="alert">{t('licences.failed')}</p>}
      {licences && licences !== 'failed' && (
        <>
          {/* Stays there, so that the filter and the place in the list are kept. */}
          <div hidden={chosen !== null}>
            <PackageList packages={licences.packages} onChoose={setChosen} />
          </div>
          {chosen && <LicenceText item={chosen} text={licences.texts[chosen.text] ?? ''} />}
        </>
      )}
    </Dialog>
  );
}

interface PackageListProps {
  packages: readonly LicensedPackage[];
  onChoose: (item: LicensedPackage) => void;
}

function PackageList({ packages, onChoose }: PackageListProps) {
  const { t } = useTranslation();
  const [query, setQuery] = useState('');
  const found = packages.filter(({ name, licence }) => matchesSearch(`${name} ${licence}`, query));
  return (
    <>
      <input
        type="text"
        aria-label={t('licences.search')}
        placeholder={t('licences.search')}
        autoComplete="off"
        spellCheck={false}
        data-tutorial-id="licences.search"
        value={query}
        onChange={(event) => {
          setQuery(event.currentTarget.value);
        }}
        className="field min-h-9"
      />
      {/* A fixed height: the window must not jump while the user is typing. */}
      <div className="-mx-2 mt-3 h-96 overflow-y-auto">
        {found.length === 0 && <p className="px-2 text-soft">{t('licences.nothingFound')}</p>}
        {kinds.map((kind) => {
          const items = found.filter((item) => item.kind === kind);
          if (items.length === 0) return null;
          return (
            <section key={kind} className="mb-3">
              <h3 className="px-2 pb-1 font-semibold">{t(`licences.kind.${kind}`)}</h3>
              <ul>
                {items.map((item) => (
                  <li key={`${item.name} ${item.version}`}>
                    <button
                      type="button"
                      data-tutorial-id="licences.package"
                      onClick={() => {
                        onChoose(item);
                      }}
                      className="list-row gap-3"
                    >
                      <span className="min-w-0 grow truncate">
                        {item.name} <span className="text-small text-soft">{item.version}</span>
                      </span>
                      <span className="shrink-0 text-small text-soft">{item.licence}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          );
        })}
      </div>
    </>
  );
}

function LicenceText({ item, text }: { item: LicensedPackage; text: string }) {
  const { t } = useTranslation();
  return (
    <div className="flex flex-col gap-2">
      {item.source && (
        <p className="break-words text-soft select-text">
          {t('licences.source', { address: item.source })}
        </p>
      )}
      {item.isStandard && <p className="text-soft">{t('licences.standard')}</p>}
      <pre
        // Can be scrolled with the keyboard as well.
        tabIndex={0}
        data-tutorial-id="licences.text"
        lang="en"
        className="h-96 overflow-y-auto rounded-lg bg-bench p-3 text-small whitespace-pre-wrap select-text"
      >
        {text}
      </pre>
    </div>
  );
}

/** Null until it is there. Read only now: the texts are long and rarely wanted. */
function useLicences(): Licences | 'failed' | null {
  const [licences, setLicences] = useState<Licences | 'failed' | null>(null);
  useEffect(() => {
    let isOpen = true;
    import('./licences.json').then(
      (file) => {
        if (isOpen) setLicences(file.default);
      },
      (error: unknown) => {
        platform.log('error', `The licences could not be read: ${String(error)}`);
        if (isOpen) setLicences('failed');
      },
    );
    return () => {
      isOpen = false;
    };
  }, []);
  return licences;
}

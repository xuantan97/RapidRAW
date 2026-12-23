import { ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Loader2 } from 'lucide-react';
import { toast } from 'react-toastify';
import CollapsibleSection from '../ui/CollapsibleSection';
import SegmentedControl from '../ui/SegmentedControl';
import Slider from '../ui/Slider';
import Text from '../ui/Text';
import { useEditorStore } from '../../store/useEditorStore';
import {
  BODY_PARTS,
  BODY_TONES,
  DEFAULT_SKIN_SETTINGS,
  FACE_SHAPES,
  FACE_TONES,
  FaceInfo,
  LIP_SHADES,
  LipShade,
  SkinSettings,
  detectFaces,
  skinSettings,
  useFaceEdits,
} from '../../hooks/useFaceEdits';

const ALL = 'all';
const BUSY_DELAY_MS = 300;

interface DragProps {
  onDragStateChange(isDragging: boolean): void;
}

type NumericSetting = Exclude<keyof SkinSettings, 'lipShade'>;
type Targets = Parameters<ReturnType<typeof useFaceEdits>['setSkin']>[0];

const Spinner = () => (
  <div className="flex justify-center py-2">
    <Loader2 size={18} className="animate-spin" />
  </div>
);

function SkinControls({
  onDragStateChange,
  sliders,
  targets,
}: DragProps & { sliders: ReadonlyArray<NumericSetting>; targets: Targets }) {
  const { t } = useTranslation();
  const { setSkin } = useFaceEdits();
  const adjustments = useEditorStore((state) => state.adjustments);
  const [isBusy, setIsBusy] = useState(false);
  const running = useRef(0);

  const found = targets.map((target) => skinSettings(adjustments, target));
  const settings =
    found.find((candidate) => sliders.some((name) => candidate[name] !== DEFAULT_SKIN_SETTINGS[name])) ??
    found[0] ??
    DEFAULT_SKIN_SETTINGS;
  const change = async (patch: Partial<SkinSettings>) => {
    running.current += 1;
    const timer = setTimeout(() => setIsBusy(true), BUSY_DELAY_MS);
    try {
      await setSkin(targets, patch);
    } catch (error) {
      toast.error(String(error), { toastId: String(error) });
    } finally {
      clearTimeout(timer);
      running.current -= 1;
      if (running.current === 0) setIsBusy(false);
    }
  };

  return (
    <>
      {sliders.map((name) => (
        <div key={name} className="flex flex-col gap-2">
          <Slider
            label={t(`editor.adjustments.face.${name}`)}
            max={100}
            min={0}
            step={1}
            value={settings[name]}
            defaultValue={DEFAULT_SKIN_SETTINGS[name]}
            fillOrigin="min"
            onChange={(e) => void change({ [name]: Number(e.target.value) })}
            onDragStateChange={onDragStateChange}
          />
          {name === 'lips' && (
            <SegmentedControl
              options={LIP_SHADES.map((shade) => ({ label: t(`editor.adjustments.face.${shade}`), id: shade }))}
              value={settings.lipShade}
              onChange={(shade: string) => void change({ lipShade: shade as LipShade })}
            />
          )}
        </div>
      ))}
      {isBusy && <Spinner />}
    </>
  );
}

function FaceControls({ onDragStateChange }: DragProps) {
  const { t } = useTranslation();
  const orientationSteps = useEditorStore((state) => state.adjustments.orientationSteps);
  const [faces, setFoundFaces] = useState<Array<FaceInfo> | null>(null);
  const [selected, setSelected] = useState(ALL);

  useEffect(() => {
    let isCurrent = true;
    setFoundFaces(null);
    detectFaces()
      .then((found) => {
        if (isCurrent) setFoundFaces(found);
      })
      .catch((error) => {
        if (!isCurrent) return;
        setFoundFaces([]);
        toast.error(String(error));
      });
    return () => {
      isCurrent = false;
    };
  }, [orientationSteps]);

  const targets = useMemo(
    () =>
      (faces ?? [])
        .filter((face) => selected === ALL || String(face.index) === selected)
        .map((face) => ({ faceIndex: face.index })),
    [faces, selected],
  );

  if (!faces) return <Spinner />;
  if (faces.length === 0) return <Text>{t('editor.adjustments.face.noFaces')}</Text>;

  return (
    <div className="flex flex-col gap-2">
      {faces.length > 1 && (
        <SegmentedControl
          options={[
            { label: t('editor.adjustments.face.all'), id: ALL },
            ...faces.map((face) => ({ label: String(face.index + 1), id: String(face.index) })),
          ]}
          value={selected}
          onChange={setSelected}
        />
      )}
      <SkinControls
        onDragStateChange={onDragStateChange}
        sliders={['smooth', 'texture', 'blemishes', ...FACE_SHAPES, ...FACE_TONES]}
        targets={targets}
      />
    </div>
  );
}

function BodyControls({ onDragStateChange }: DragProps) {
  const { t } = useTranslation();
  const [selected, setSelected] = useState(ALL);
  const targets = useMemo(
    () => BODY_PARTS.filter((part) => selected === ALL || part === selected).map((bodyPart) => ({ bodyPart })),
    [selected],
  );

  return (
    <div className="flex flex-col gap-2">
      <SegmentedControl
        options={[
          { label: t('editor.adjustments.face.all'), id: ALL },
          ...BODY_PARTS.map((part) => ({ label: t(`editor.masks.settings.faceParts.${part}`), id: part })),
        ]}
        value={selected}
        onChange={setSelected}
      />
      <SkinControls
        onDragStateChange={onDragStateChange}
        sliders={['smooth', 'texture', ...BODY_TONES]}
        targets={targets}
      />
    </div>
  );
}

function Section({ children, title }: { children: ReactNode; title: string }) {
  const [isOpen, setIsOpen] = useState(false);

  return (
    <div className="shrink-0 group">
      <CollapsibleSection
        canToggleVisibility={false}
        isContentVisible
        isOpen={isOpen}
        onToggle={() => setIsOpen((open) => !open)}
        title={title}
      >
        {isOpen && children}
      </CollapsibleSection>
    </div>
  );
}

export default function FaceSection({ onDragStateChange }: DragProps) {
  const { t } = useTranslation();
  const path = useEditorStore((state) => (state.selectedImage?.isReady ? state.selectedImage.path : null));

  return (
    <>
      <Section title={t('editor.adjustments.face.title')}>
        {path && <FaceControls key={path} onDragStateChange={onDragStateChange} />}
      </Section>
      <Section title={t('editor.adjustments.face.body')}>
        {path && <BodyControls key={path} onDragStateChange={onDragStateChange} />}
      </Section>
    </>
  );
}

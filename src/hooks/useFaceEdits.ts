import { useMemo } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useTranslation } from 'react-i18next';
import { v4 as uuidv4 } from 'uuid';
import { useEditorStore } from '../store/useEditorStore';
import { Mask, SubMask } from '../types/masks';
import { Invokes } from '../types/invokes';
import {
  Adjustments,
  AiPatch,
  HueSatLum,
  INITIAL_MASK_ADJUSTMENTS,
  INITIAL_MASK_CONTAINER,
  MaskAdjustments,
  MaskContainer,
} from '../utils/adjustments';
import { createSubMask, geometryAnchor } from '../utils/maskUtils';
import { originalLoaded } from '../utils/backendPayload';
import { unretouched } from './useAiMasking';
import { useEditorActions } from './useEditorActions';

export interface FaceInfo {
  index: number;
  center: [number, number];
  size: number;
  angle: number;
}

export const BODY_PARTS = ['neck', 'arms', 'legs'] as const;
export type BodyPart = (typeof BODY_PARTS)[number];

export const LIP_SHADES = ['pink', 'red', 'coral', 'brown'] as const;
export type LipShade = (typeof LIP_SHADES)[number];

export const FACE_TONES = ['cheeks', 'underEyes', 'lips', 'teeth', 'eyes'] as const;
export const BODY_TONES = ['brighten', 'even'] as const;
export const FACE_SHAPES = ['slim', 'chin', 'nose', 'bigEyes'] as const;
export type FaceShape = (typeof FACE_SHAPES)[number];
export type Tone = (typeof FACE_TONES)[number] | (typeof BODY_TONES)[number];

export interface SkinSettings extends Record<Tone | FaceShape, number> {
  smooth: number;
  texture: number;
  blemishes: number;
  lipShade: LipShade;
}

type SkinTarget = { faceIndex: number } | { bodyPart: BodyPart };

export const DEFAULT_SKIN_SETTINGS: SkinSettings = {
  smooth: 0,
  texture: 70,
  blemishes: 0,
  slim: 0,
  chin: 0,
  nose: 0,
  bigEyes: 0,
  cheeks: 0,
  underEyes: 0,
  lips: 0,
  lipShade: 'pink',
  teeth: 0,
  eyes: 0,
  brighten: 0,
  even: 0,
};

interface Blemish {
  x: number;
  y: number;
  sourceX: number;
  sourceY: number;
  size: number;
  feather: number;
  score: number;
  isMole: boolean;
}

interface ShapeStrokes {
  shape: FaceShape;
  liquifyMode: string;
  lines: Array<unknown>;
}

const FACE_TONE_PARTS: Partial<Record<Tone, Array<string>>> = {
  cheeks: ['cheeks'],
  underEyes: ['underEyes'],
  lips: ['lips'],
  teeth: ['teeth'],
  eyes: ['eyeWhites', 'iris'],
};

const tinted = (hue: number, saturation: number) => ({
  colorGrading: { ...INITIAL_MASK_ADJUSTMENTS.colorGrading, global: { hue, saturation, luminance: 0 } },
});

const mixed = (hsl: Record<string, HueSatLum>) => ({ hsl: { ...INITIAL_MASK_ADJUSTMENTS.hsl, ...hsl } });

const faded = (saturation: number, redHue: number) =>
  mixed({
    reds: { hue: redHue, saturation, luminance: 0 },
    magentas: { hue: 0, saturation, luminance: 0 },
  });

const LIP_LOOKS: Record<LipShade, Partial<MaskAdjustments>> = {
  pink: { ...tinted(335, 70), exposure: 0.2, ...faded(-40, 0) },
  red: { ...tinted(355, 80), exposure: -0.15 },
  coral: { ...tinted(17, 75), exposure: 0.15, ...faded(-28, 20) },
  brown: { ...tinted(20, 40), exposure: -0.2, ...faded(-40, 30) },
};

const TONE_LOOKS: Record<Exclude<Tone, 'lips'>, Partial<MaskAdjustments>> = {
  cheeks: tinted(325, 35),
  underEyes: { exposure: 0.35, shadows: 20, clarity: -20 },
  teeth: {
    exposure: 0.3,
    ...mixed({
      oranges: { hue: 0, saturation: -50, luminance: 0 },
      yellows: { hue: 0, saturation: -70, luminance: 0 },
    }),
  },
  eyes: { exposure: 0.45, contrast: 15, ...mixed({ reds: { hue: 0, saturation: -40, luminance: 0 } }) },
  brighten: { exposure: 0.5 },
  even: mixed({
    reds: { hue: 20, saturation: -30, luminance: 10 },
    oranges: { hue: 0, saturation: -10, luminance: 0 },
  }),
};

const pendingMasks = new Map<string, Promise<void>>();

const isFor = (subMask: SubMask, target: SkinTarget) =>
  'bodyPart' in target
    ? subMask.parameters?.bodyPart === target.bodyPart
    : subMask.parameters?.faceIndex === target.faceIndex;

const isSmoothing = (subMask: SubMask, target: SkinTarget) => subMask.type === Mask.Retouch && isFor(subMask, target);

const isTone = (subMask: SubMask, target: SkinTarget, tone: Tone) =>
  subMask.parameters?.skinTone === tone && isFor(subMask, target);

const isShape = (subMask: SubMask, target: SkinTarget) =>
  subMask.type === Mask.Liquify && subMask.parameters?.faceShape !== undefined && isFor(subMask, target);

const isBlemish = (subMask: SubMask, target: SkinTarget) =>
  subMask.type === Mask.Heal && subMask.parameters?.blemishScore !== undefined && isFor(subMask, target);

const retouchesOf = ({ aiPatches }: Adjustments, target: SkinTarget, is: typeof isShape) =>
  (aiPatches ?? []).flatMap((patch) => patch.subMasks).filter((subMask) => is(subMask, target));

export const blemishesOf = (adjustments: Adjustments, target: SkinTarget) =>
  retouchesOf(adjustments, target, isBlemish);

// Moles are part of how someone looks, so the slider never removes them; `pinned` is a choice made for one spot.
const showsBlemish = ({ parameters }: SubMask, level: number) =>
  level > 0 && (parameters.pinned ?? (!parameters.isMole && parameters.blemishScore >= 1 - level / 100));

const smoothingOf = ({ aiPatches }: Adjustments, target: SkinTarget) =>
  aiPatches?.flatMap((patch) => patch.subMasks).find((subMask) => isSmoothing(subMask, target));

const toneOf = ({ masks }: Adjustments, target: SkinTarget, tone: Tone) =>
  masks?.flatMap((mask) => mask.subMasks).find((subMask) => isTone(subMask, target, tone));

export const skinSettings = (adjustments: Adjustments, target: SkinTarget): SkinSettings => {
  const settings = { ...DEFAULT_SKIN_SETTINGS };
  const smoothing = smoothingOf(adjustments, target)?.parameters;
  if (smoothing) {
    settings.smooth = smoothing.intensity;
    settings.texture = smoothing.texture;
  }
  for (const tone of [...FACE_TONES, ...BODY_TONES]) {
    settings[tone] = toneOf(adjustments, target, tone)?.opacity ?? 0;
  }
  for (const { visible, parameters } of retouchesOf(adjustments, target, isShape)) {
    settings[parameters.faceShape as FaceShape] = visible ? parameters.pressure : 0;
  }
  settings.blemishes = blemishesOf(adjustments, target)[0]?.parameters.blemishLevel ?? 0;
  settings.lipShade = toneOf(adjustments, target, 'lips')?.parameters?.lipShade ?? settings.lipShade;
  return settings;
};

const placeTone = (masks: Array<MaskContainer>, subMask: SubMask, name: string): Array<MaskContainer> => {
  const { skinTone, lipShade } = subMask.parameters as { skinTone: Tone; lipShade?: LipShade };
  const home = masks.find((mask) =>
    mask.subMasks.some((other) => other.parameters?.skinTone === skinTone && other.parameters?.lipShade === lipShade),
  );
  if (home) {
    return masks.map((mask) => (mask === home ? { ...mask, subMasks: [...mask.subMasks, subMask] } : mask));
  }
  const look = skinTone === 'lips' ? LIP_LOOKS[lipShade ?? DEFAULT_SKIN_SETTINGS.lipShade] : TONE_LOOKS[skinTone];
  return [
    ...masks,
    {
      ...INITIAL_MASK_CONTAINER,
      id: uuidv4(),
      name,
      adjustments: { ...structuredClone(INITIAL_MASK_ADJUSTMENTS), ...look },
      subMasks: [subMask],
    },
  ];
};

const removeSubMask = (masks: Array<MaskContainer>, subMask: SubMask) =>
  masks
    .map((mask) => ({ ...mask, subMasks: mask.subMasks.filter((other) => other.id !== subMask.id) }))
    .filter((mask) => mask.subMasks.length > 0);

const loadedPhoto = async () => {
  await originalLoaded();
  const { selectedImage, adjustments } = useEditorStore.getState();
  if (!selectedImage?.isReady) throw new Error('No photo is loaded');
  return { image: selectedImage, adjustments };
};

export const detectFaces = async (): Promise<Array<FaceInfo>> => {
  const { image, adjustments } = await loadedPhoto();
  return invoke(Invokes.DetectAiFaces, {
    jsAdjustments: unretouched(adjustments),
    path: image.path,
  });
};

class RegionNotFound extends Error {}

const sameMask = (adjustments: Adjustments, target: SkinTarget, parts: Array<string>) => {
  const anchor = JSON.stringify(geometryAnchor(adjustments));
  return [...(adjustments.masks || []), ...(adjustments.aiPatches || [])]
    .flatMap((container) => container.subMasks)
    .find(
      ({ parameters, ...subMask }) =>
        subMask.type === Mask.AiFace &&
        isFor({ ...subMask, parameters }, target) &&
        !!parameters?.maskDataBase64 &&
        !parameters.grow &&
        !parameters.feather &&
        parameters.parts?.join() === parts.join() &&
        JSON.stringify(parameters.anchor) === anchor,
    );
};

const skinMask = async (target: SkinTarget, parts: Array<string>): Promise<SubMask> => {
  const { image, adjustments } = await loadedPhoto();
  const known = sameMask(adjustments, target, parts);
  if (known) {
    return {
      ...createSubMask(Mask.AiFace, image),
      parameters: { ...known.parameters, skinTone: undefined, lipShade: undefined },
    };
  }
  const { noResult, ...mask } = await invoke<Record<string, unknown>>(Invokes.GenerateAiFaceMask, {
    jsAdjustments: unretouched(adjustments),
    path: image.path,
    parts,
    ...('faceIndex' in target && { faceIndex: target.faceIndex }),
    flipHorizontal: adjustments.flipHorizontal,
    flipVertical: adjustments.flipVertical,
    orientationSteps: adjustments.orientationSteps,
    rotation: adjustments.rotation,
  });
  if (noResult) throw new RegionNotFound(String(noResult));
  if (useEditorStore.getState().selectedImage?.path !== image.path) throw new Error('The photo changed');
  const subMask = createSubMask(Mask.AiFace, image);
  return {
    ...subMask,
    parameters: { ...subMask.parameters, ...mask, ...target, anchor: geometryAnchor(adjustments) },
  };
};

const analyzeFace = async <T>(command: Invokes, faceIndex: number) => {
  const { image, adjustments } = await loadedPhoto();
  const result = await invoke<T>(command, { jsAdjustments: unretouched(adjustments), path: image.path, faceIndex });
  if (useEditorStore.getState().selectedImage?.path !== image.path) throw new Error('The photo changed');
  return { image, result, anchor: geometryAnchor(adjustments) };
};

// Heals read the untouched photo and reshaping moves everything done before it, so they go first and last.
const placePatch = (patches: Array<AiPatch> | null | undefined, patch: AiPatch): Array<AiPatch> => {
  const type = patch.subMasks[0]?.type;
  const all = patches ?? [];
  if (type === Mask.Heal) return [patch, ...all];
  const shapes = all.findIndex((other) => other.subMasks.some((subMask) => subMask.parameters?.faceShape));
  if (type === Mask.Liquify || shapes < 0) return [...all, patch];
  return [...all.slice(0, shapes), patch, ...all.slice(shapes)];
};

export function useFaceEdits() {
  const { t } = useTranslation();
  const { setAdjustments } = useEditorActions();

  return useMemo(() => {
    const nameOf = (target: SkinTarget) =>
      'bodyPart' in target
        ? t(`editor.masks.settings.faceParts.${target.bodyPart}`)
        : t('editor.adjustments.face.patch', { number: target.faceIndex + 1 });

    const once = async (key: string, create: () => Promise<void>) => {
      const { path } = (await loadedPhoto()).image;
      const fullKey = `${path}:${key}`;
      const pending = pendingMasks.get(fullKey) ?? create().finally(() => pendingMasks.delete(fullKey));
      pendingMasks.set(fullKey, pending);
      await pending;
    };

    const addPatch = (name: string, subMasks: Array<SubMask>) => {
      const patch: AiPatch = {
        id: uuidv4(),
        invert: false,
        isLoading: false,
        name,
        patchData: null,
        prompt: '',
        subMasks,
        visible: true,
      };
      setAdjustments((prev: Adjustments) => ({ ...prev, aiPatches: placePatch(prev.aiPatches, patch) }));
    };

    const addSmoothing = async (target: SkinTarget) => {
      const faces = await detectFaces();
      const own = 'faceIndex' in target ? faces.filter((face) => face.index === target.faceIndex) : faces;
      if (own.length === 0) throw new RegionNotFound('No faces found');
      const skin = await skinMask(target, 'bodyPart' in target ? [target.bodyPart] : ['faceSkin']);
      const { image } = await loadedPhoto();
      addPatch(nameOf(target), [
        {
          ...createSubMask(Mask.Retouch, image),
          parameters: {
            lines: [],
            intensity: DEFAULT_SKIN_SETTINGS.smooth,
            texture: DEFAULT_SKIN_SETTINGS.texture,
            faceSize: own.reduce((sum, face) => sum + face.size, 0) / own.length,
            ...target,
          },
        },
        skin,
      ]);
    };

    const addShapes = async (target: { faceIndex: number }) => {
      const { image, result, anchor } = await analyzeFace<Array<ShapeStrokes> | null>(
        Invokes.FaceShapeStrokes,
        target.faceIndex,
      );
      if (!result) throw new RegionNotFound('This face is turned too far to the side to be reshaped');
      addPatch(
        `${nameOf(target)} - ${t('editor.adjustments.face.shape')}`,
        result.map(({ shape, ...strokes }) => ({
          ...createSubMask(Mask.Liquify, image),
          name: t(`editor.adjustments.face.${shape}`),
          visible: false,
          parameters: { ...strokes, ...target, faceShape: shape, pressure: 0, anchor },
        })),
      );
    };

    const addBlemishes = async (target: { faceIndex: number }) => {
      const { image, result, anchor } = await analyzeFace<Array<Blemish>>(Invokes.FindFaceBlemishes, target.faceIndex);
      if (result.length === 0) throw new RegionNotFound('No blemishes found');
      addPatch(
        `${nameOf(target)} - ${t('editor.adjustments.face.blemishes')}`,
        result.map(({ x, y, size, feather, score, ...spot }, index) => ({
          ...createSubMask(Mask.Heal, image),
          name: `${t('masks.types.heal')} ${index + 1}`,
          visible: false,
          parameters: {
            ...spot,
            ...target,
            lines: [{ tool: 'brush', brushSize: size, feather, points: [{ x, y }] }],
            blemishScore: score,
            blemishLevel: 0,
            anchor,
          },
        })),
      );
    };

    const addTone = async (target: SkinTarget, tone: Tone) => {
      const parts = 'bodyPart' in target ? [target.bodyPart] : FACE_TONE_PARTS[tone];
      if (!parts) return;
      const mask = await skinMask(target, parts);
      const subMask: SubMask = {
        ...mask,
        name: nameOf(target),
        opacity: 0,
        parameters: {
          ...mask.parameters,
          skinTone: tone,
          ...(tone === 'lips' && { lipShade: DEFAULT_SKIN_SETTINGS.lipShade }),
        },
      };
      setAdjustments((prev: Adjustments) => ({
        ...prev,
        masks: placeTone(prev.masks || [], subMask, t(`editor.adjustments.face.${tone}`)),
      }));
    };

    const setSkin = async (targets: Array<SkinTarget>, settings: Partial<SkinSettings>) => {
      const { path } = (await loadedPhoto()).image;
      const tones = [...FACE_TONES, ...BODY_TONES].filter((tone) => settings[tone] !== undefined);
      const missing: Array<SkinTarget> = [];
      let notFound: RegionNotFound | null = null;
      for (const target of targets) {
        const key = JSON.stringify(target);
        try {
          const current = () => useEditorStore.getState().adjustments;
          if ((settings.smooth !== undefined || settings.texture !== undefined) && !smoothingOf(current(), target)) {
            await once(`${key}:smooth`, () => addSmoothing(target));
          }
          if ('faceIndex' in target) {
            if (FACE_SHAPES.some((shape) => settings[shape]) && !retouchesOf(current(), target, isShape).length) {
              await once(`${key}:shape`, () => addShapes(target));
            }
            if (settings.blemishes && !blemishesOf(current(), target).length) {
              await once(`${key}:blemishes`, () => addBlemishes(target));
            }
          }
          for (const tone of [...FACE_TONES, ...BODY_TONES]) {
            const isNeeded = !!settings[tone] || (tone === 'lips' && settings.lipShade !== undefined);
            if (isNeeded && !toneOf(current(), target, tone)) {
              await once(`${key}:${tone}`, () => addTone(target, tone));
            }
          }
        } catch (error) {
          if (!(error instanceof RegionNotFound)) throw error;
          notFound = error;
          missing.push(target);
        }
      }
      if (notFound && missing.length === targets.length) throw notFound;
      if (useEditorStore.getState().selectedImage?.path !== path) return missing;

      setAdjustments((prev: Adjustments) => {
        const aiPatches = (prev.aiPatches || []).map((patch) => ({
          ...patch,
          subMasks: patch.subMasks.map((subMask) => {
            const { parameters } = subMask;
            if (targets.some((target) => isSmoothing(subMask, target))) {
              return {
                ...subMask,
                parameters: {
                  ...parameters,
                  ...(settings.smooth !== undefined && { intensity: settings.smooth }),
                  ...(settings.texture !== undefined && { texture: settings.texture }),
                },
              };
            }
            if (targets.some((target) => isShape(subMask, target))) {
              const level = settings[parameters.faceShape as FaceShape];
              if (level === undefined) return subMask;
              return {
                ...subMask,
                visible: level > 0,
                parameters: { ...parameters, pressure: level },
              };
            }
            const level = settings.blemishes;
            if (level !== undefined && targets.some((target) => isBlemish(subMask, target))) {
              return {
                ...subMask,
                visible: showsBlemish(subMask, level),
                parameters: { ...parameters, blemishLevel: level },
              };
            }
            return subMask;
          }),
        }));
        let masks = (prev.masks || []).map((mask) => ({
          ...mask,
          subMasks: mask.subMasks.map((subMask) => {
            const tone = tones.find((name) => targets.some((target) => isTone(subMask, target, name)));
            return tone ? { ...subMask, opacity: settings[tone] ?? subMask.opacity } : subMask;
          }),
        }));
        const { lipShade } = settings;
        if (lipShade) {
          for (const target of targets) {
            const lips = toneOf({ ...prev, masks }, target, 'lips');
            if (!lips || lips.parameters?.lipShade === lipShade) continue;
            const moved = { ...lips, parameters: { ...lips.parameters, lipShade } };
            masks = placeTone(removeSubMask(masks, lips), moved, t('editor.adjustments.face.lips'));
          }
        }
        return { ...prev, aiPatches, masks };
      });
      return missing;
    };

    const pinBlemishes = (ids: Array<string>, isHealed: boolean) =>
      setAdjustments((prev: Adjustments) => ({
        ...prev,
        aiPatches: (prev.aiPatches || []).map((patch) => ({
          ...patch,
          subMasks: patch.subMasks.map((subMask) =>
            ids.includes(subMask.id)
              ? { ...subMask, visible: isHealed, parameters: { ...subMask.parameters, pinned: isHealed } }
              : subMask,
          ),
        })),
      }));

    return { setSkin, pinBlemishes };
  }, [setAdjustments, t]);
}

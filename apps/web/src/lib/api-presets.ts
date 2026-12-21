/**
 * The preset routes, split out of `$lib/api` to keep that file within its line limit.
 *
 * A preset is a programme with its options, saved from what the appliance holds and started in one
 * frame. Saving, changing, deleting and starting are mutations and carry the credential.
 */

import type { Preset, PresetRequest, PresetUpdate } from '$lib/api-types';
import {
  ApiRequestError,
  apiUrl,
  type AuthHeaders,
  errorMessage,
  type FetchLike,
  jsonPost,
  parseJsonBody,
  readJson,
  readWriteOutcome,
} from '$lib/api-http';
import type { ApiClient } from '$lib/api';

function presetsUrl(slug: string, id?: string): string {
  const base = `/devices/${encodeURIComponent(slug)}/presets`;
  return apiUrl(id === undefined ? base : `${base}/${encodeURIComponent(id)}`);
}

export function presetRoutes(
  doFetch: FetchLike,
  authHeaders: AuthHeaders,
): Pick<ApiClient, 'presets' | 'savePreset' | 'updatePreset' | 'deletePreset' | 'startPreset'> {
  return {
    presets: async (slug) => readJson<Preset[]>(await doFetch(presetsUrl(slug))),

    savePreset: async (slug, name) => {
      const body: PresetRequest = { name };
      return readJson<Preset>(
        await doFetch(presetsUrl(slug), jsonPost(body, authHeaders('application/json'))),
      );
    },

    updatePreset: async (slug, id, update: PresetUpdate) =>
      readJson<Preset>(
        await doFetch(presetsUrl(slug, id), {
          method: 'PUT',
          headers: authHeaders('application/json'),
          body: JSON.stringify(update),
        }),
      ),

    deletePreset: async (slug, id) => {
      const response = await doFetch(presetsUrl(slug, id), {
        method: 'DELETE',
        headers: authHeaders(),
      });
      if (!response.ok) {
        throw new ApiRequestError(
          response.status,
          errorMessage(await parseJsonBody(response), response.status),
        );
      }
    },

    startPreset: async (slug, id) =>
      readWriteOutcome(
        await doFetch(
          `${presetsUrl(slug, id)}/start`,
          jsonPost({}, authHeaders('application/json')),
        ),
      ),
  };
}

/**
 * The consumption routes, split out of `$lib/api` to keep that file within its line limit: each
 * appliance's recorded runs, and which Home Assistant meter and price they are measured with.
 */

import type { ConsumptionChoices, ConsumptionSettings, Run } from '$lib/api-types';
import {
  ApiRequestError,
  apiUrl,
  type AuthHeaders,
  errorMessage,
  type FetchLike,
  jsonPost,
  parseJsonBody,
  readJson,
} from '$lib/api-http';
import type { ApiClient } from '$lib/api';

export function consumptionRoutes(
  doFetch: FetchLike,
  authHeaders: AuthHeaders,
): Pick<
  ApiClient,
  'runs' | 'deleteRun' | 'consumption' | 'consumptionChoices' | 'saveConsumption'
> {
  return {
    runs: async (slug) =>
      readJson<Run[]>(await doFetch(apiUrl(`/devices/${encodeURIComponent(slug)}/runs`))),

    deleteRun: async (slug, startedMs) => {
      const response = await doFetch(
        apiUrl(`/devices/${encodeURIComponent(slug)}/runs/${String(startedMs)}`),
        { method: 'DELETE', headers: authHeaders() },
      );
      if (!response.ok) {
        throw new ApiRequestError(
          response.status,
          errorMessage(await parseJsonBody(response), response.status),
        );
      }
    },

    consumption: async () => readJson<ConsumptionSettings>(await doFetch(apiUrl('/consumption'))),

    consumptionChoices: async () =>
      readJson<ConsumptionChoices>(await doFetch(apiUrl('/consumption/choices'))),

    saveConsumption: async (settings) =>
      readJson<ConsumptionSettings>(
        await doFetch(apiUrl('/consumption'), {
          ...jsonPost(settings, authHeaders('application/json')),
          method: 'PUT',
        }),
      ),
  };
}

import http from 'k6/http';
import { check } from 'k6';

export const options = { scenarios: { steady: { executor: 'constant-arrival-rate', rate: 200, timeUnit: '1s', duration: '5m', preAllocatedVUs: 50, maxVUs: 400 } }, thresholds: { http_req_failed: ['rate<0.01'], http_req_duration: ['p(99)<500'] } };
export default function () { const response = http.post(`${__ENV.GHOST_URL}/v1/runs`, JSON.stringify({ prompt: 'calculate 2+2', provider: 'mock' }), { headers: { 'Content-Type': 'application/json' } }); check(response, { 'accepted': (r) => r.status === 200 }); }

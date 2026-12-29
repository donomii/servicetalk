"""Real HTTP queue expiration, bounded tombstones and same-ID recovery on either VM."""
import concurrent.futures
import json
import socket
import time
import unittest

import admission
from integration import request, send


class QueueDeadlineTests(unittest.TestCase):
    queue_wait = 150
    setUp = admission.AdmissionTests.setUp
    start = admission.AdmissionTests.start
    stop = admission.AdmissionTests.stop
    outstanding = admission.AdmissionTests.outstanding

    def wait_for(self, predicate):
        deadline = time.monotonic() + 4
        while time.monotonic() < deadline:
            if predicate():
                return
            time.sleep(.005)
        self.fail('mailbox did not reach expected state')

    def begin_active(self, pool, identity='active'):
        before = request(self.inventory, '/test-outstanding', 'GET')[1]['started']
        self.gate.touch()
        future = pool.submit(send, self.inventory, 'reserve:quantity:withId:', 'pen', 1, identity)
        self.wait_for(lambda: request(self.inventory, '/test-outstanding', 'GET')[1]['started'] > before)
        return future

    def test_expiry_skips_execution_retains_bounded_slots_and_allows_same_id_retry(self):
        with concurrent.futures.ThreadPoolExecutor(max_workers=32) as pool:
            active = self.begin_active(pool)
            try:
                queued = [pool.submit(send, self.inventory, 'reserve:quantity:withId:',
                                      'notebook', 1, f'expired-{i}') for i in range(31)]
                replies = [future.result(timeout=4) for future in queued]
                self.assertEqual(replies, [(503, {'error':
                    'Queue wait expired; message not executed; retry later'})] * 31)
                self.assertFalse(active.done(), 'running invocation must not expire')
                records = [json.loads(line) for line in (self.path / f'{self.inventory}.log').read_text().splitlines()
                           if line.startswith('{')]
                expired_ids = {r['requestId'] for r in records if r['event'] == 'message.reply' and r['status'] == 503}
                self.assertEqual(len(expired_ids), 31)
                self.assertFalse(expired_ids & {r['requestId'] for r in records if r['event'] == 'message.started'})
                self.assertEqual(self.outstanding(), 32, 'tombstones still occupy bounded slots')
                for _ in range(8):
                    self.assertEqual(send(self.inventory, 'catalog'),
                                     (503, {'error': 'Service busy; retry later'}))
                self.assertEqual(request(self.inventory, '/health', 'GET')[0], 200)
                self.assertEqual(request(self.inventory, '/capabilities', 'GET')[0], 200)
            finally:
                self.gate.unlink(missing_ok=True)
            self.assertEqual(active.result(timeout=4)[0], 200)
        self.wait_for(lambda: self.outstanding() == 0)
        for i in range(31):
            self.assertEqual(send(self.inventory, 'reservation:', f'expired-{i}'), (200, {'result': None}))
        retried = send(self.inventory, 'reserve:quantity:withId:', 'notebook', 1, 'expired-0')
        self.assertEqual(retried[0], 200)
        self.assertEqual(send(self.inventory, 'reserve:quantity:withId:', 'notebook', 1, 'expired-0'), retried)
        self.assertEqual({p['sku']: p['available'] for p in send(self.inventory, 'catalog')[1]['result']},
                         {'notebook': 9, 'pen': 24})

    def test_inventory_queue_timeout_leaves_order_pending_for_explicit_recovery(self):
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
            active = self.begin_active(pool)
            try:
                code, body = send(self.orders, 'place:quantity:withId:', 'notebook', 2, 'recover-expired')
                self.assertEqual(code, 502)
                self.assertIn('message not executed', body['error'])
                self.assertEqual(send(self.orders, 'order:', 'recover-expired')[1]['result']['status'], 'pending')
            finally:
                self.gate.unlink(missing_ok=True)
            self.assertEqual(active.result(timeout=4)[0], 200)
        self.wait_for(lambda: self.outstanding() == 0)
        self.assertEqual(send(self.inventory, 'reservation:', 'recover-expired'), (200, {'result': None}))
        recovered = send(self.orders, 'recover:', 'recover-expired')
        self.assertEqual(recovered[1]['result']['status'], 'confirmed')
        self.assertEqual(send(self.orders, 'recover:', 'recover-expired'), recovered)
        self.assertEqual({p['sku']: p['available'] for p in send(self.inventory, 'catalog')[1]['result']},
                         {'notebook': 8, 'pen': 24})

    def test_completion_before_timeout_and_receiver_errors_do_not_lose_signals_or_slots(self):
        for cycle in range(3):
            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                active = self.begin_active(pool, f'active-{cycle}')
                try:
                    queued = pool.submit(send, self.inventory, 'reserve:quantity:withId:', 'pen', 0, f'invalid-{cycle}')
                    self.wait_for(lambda: self.outstanding() == 2)
                finally:
                    self.gate.unlink(missing_ok=True)
                self.assertEqual(active.result(timeout=4)[0], 200)
                self.assertEqual(queued.result(timeout=4)[0], 422)
            self.wait_for(lambda: self.outstanding() == 0)

    def test_disconnected_queued_request_expires_without_late_execution(self):
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
            active = self.begin_active(pool)
            try:
                body = json.dumps({'selector': 'reserve:quantity:withId:',
                                   'arguments': ['notebook', 1, 'disconnected-expired']}).encode()
                with socket.create_connection(('127.0.0.1', self.inventory), timeout=3) as sock:
                    sock.sendall((f'POST /messages HTTP/1.1\r\nHost: 127.0.0.1\r\n'
                                  f'Content-Type: application/json\r\nContent-Length: {len(body)}\r\n'
                                  'Connection: close\r\n\r\n').encode() + body)
                    self.wait_for(lambda: self.outstanding() == 2)
                # Wait beyond the server's queue timer while the receiver remains gated.
                time.sleep(.4)
                self.assertEqual(self.outstanding(), 2)
                self.assertFalse(active.done())
            finally:
                self.gate.unlink(missing_ok=True)
            self.assertEqual(active.result(timeout=4)[0], 200)
        self.wait_for(lambda: self.outstanding() == 0)
        self.assertEqual(send(self.inventory, 'reservation:', 'disconnected-expired'), (200, {'result': None}))


if __name__ == '__main__':
    unittest.main(verbosity=2)

"""Offline tests of the restricted Artificers reader. No real notes or keys."""
from datetime import datetime,timezone
from pathlib import Path
from tempfile import TemporaryDirectory
import json
import runpy
import unittest

reader = runpy.run_path(str(Path(__file__).with_name('feedback-inbox.py')))
Error = reader['InboxError']
PREFIX = reader['PREFIX']
FIRST = PREFIX + '1800000000-' + 'a'*32 + '.json'
SECOND = PREFIX + '1799999999-' + 'b'*32 + '.json'


class Fixture(reader['Reader']):
    def __init__(self):
        self.queries = []

    def fetch(self, key='',query=None,maximum=8192):
        if not key:
            self.queries.append(query.copy())
            if len(self.queries)==1:
                return f'<ListBucketResult xmlns="urn:storage"><IsTruncated>true</IsTruncated><NextContinuationToken>page/2</NextContinuationToken><Contents><Key>{SECOND}</Key></Contents><Contents><Key>other/private</Key></Contents></ListBucketResult>'.encode()
            return f'<ListBucketResult><Contents><Key>{FIRST}</Key></Contents><Contents><Key>{SECOND}</Key></Contents></ListBucketResult>'.encode()
        if key==SECOND:
            return b'{"version":false}'
        return json.dumps({'version':1,'submitted_at':int(datetime(2026,12,15,tzinfo=timezone.utc).timestamp()),'note':{
            'message':'<script>alert(1)</script> & tea\nAnother line.', 'kind':'idea',
            'details':{'layout':'touch','area':'lab','play':'live_leader','build':'abc123def789abcc'}}}).encode()


class TestInbox(unittest.TestCase):
    def test_prefix_pagination_newest_first(self):
        viewer=Fixture()
        self.assertEqual(viewer.keys(),[FIRST,SECOND])
        self.assertEqual(viewer.queries[1]['continuation-token'],'page/2')
        self.assertTrue(all(p['prefix']==PREFIX for p in viewer.queries))

    def test_literal_text_and_invalid_records(self):
        viewer=Fixture()
        html=reader['inbox'](viewer,viewer.keys())
        self.assertNotIn('<script',html)
        self.assertIn('&lt;script&gt;',html)
        self.assertIn('1 unreadable',html)
        self.assertIn('Lab · Touch · Live, leader rules · Build abc123def789abcc',html)
        self.assertIn("default-src 'none'",html)
        self.assertIn('No feedback yet',reader['inbox'](viewer,[]))
        for key in ['../outside',PREFIX+'nested/file',PREFIX+'bad?response-header=1']:
            with self.assertRaises(Error):
                reader['render_report'](key,b'{}')

    def test_private_output_is_not_a_credential_or_arbitrary_file(self):
        with TemporaryDirectory() as directory:
            p=Path(directory)
            secret=p/'key.html'
            secret.write_text('example only')
            with self.assertRaises(Error):
                reader['private_path'](secret,present=True)
            secret.chmod(0o600)
            with self.assertRaises(Error):
                reader['save_page'](secret,'new text',secret)
            out=p/'inbox.html'
            out.symlink_to(secret)
            with self.assertRaises(Error):
                reader['save_page'](out,'not allowed',secret)
            out.unlink()
            out.write_text('prior')
            out.chmod(0o600)
            with self.assertRaises(Error):
                reader['save_page'](out,'new text',secret)
            out.unlink()
            for _ in range(2):
                reader['save_page'](out,reader['inbox'](Fixture(),[]),secret)
                self.assertEqual(out.stat().st_mode&0o777,0o600)
            self.assertEqual(secret.read_text(),'example only')

    def test_terminal_text_cannot_inject_controls(self):
        body=json.dumps({'version':1,'submitted_at':1800000000,'note':{
            'kind':'bug','message':'line one\x1b[2J‮gnp.exe\n#deadbeef  Bug  fake header'}}).encode()
        text=reader['render_text'](reader['parse_report'](FIRST,body))
        self.assertNotIn('\x1b',text)
        self.assertNotIn('‮',text)
        head,*lines=text.split('\n')
        self.assertTrue(head.startswith('#aaaaaaaa  Bug'))
        self.assertTrue(all(line.startswith('    | ') for line in lines))
        self.assertEqual(len(lines),2)

    def test_json_record_fields(self):
        viewer=Fixture()
        rows,skipped=reader['reports'](viewer,viewer.keys())
        self.assertEqual(skipped,1)
        self.assertEqual(rows[0]['id'],'aaaaaaaa')
        self.assertEqual(rows[0]['area'],'Lab')
        self.assertEqual(rows[0]['play'],'Live, leader rules')
        self.assertEqual(rows[0]['submitted'],'2026-12-15T00:00:00Z')
        json.dumps(rows)

    def test_select_by_date_and_seen_without_bodies(self):
        from datetime import date
        names=[FIRST,SECOND]  # 2027-01-15 08:00:00 and 07:59:59 UTC
        select=reader['select']
        self.assertEqual(select(names,since=date(2027,1,15)),names)
        self.assertEqual(select(names,since=date(2027,1,16)),[])
        self.assertEqual(select(names,seen={FIRST}),[SECOND])

    def test_ids_resolve_exactly(self):
        resolve=reader['resolve_ids']
        self.assertEqual(resolve([FIRST,SECOND],['#aaaaaaaa','BBBBBBBB']),[FIRST,SECOND])
        for bad in ['cccccccc','aaaa','../x']:
            with self.assertRaises(Error):
                resolve([FIRST,SECOND],[bad])

    def test_seen_list_is_private_and_validated(self):
        with TemporaryDirectory() as directory:
            path=Path(directory)/'state'/'seen'
            self.assertEqual(reader['read_seen'](path),set())
            reader['write_seen'](path,{FIRST})
            self.assertEqual(path.stat().st_mode&0o777,0o600)
            self.assertEqual(path.parent.stat().st_mode&0o777,0o700)
            self.assertEqual(reader['read_seen'](path),{FIRST})
            path.write_text('not a key\n')
            with self.assertRaises(Error):
                reader['read_seen'](path)
            link=Path(directory)/'link'
            link.symlink_to(path)
            with self.assertRaises(Error):
                reader['read_seen'](link)
            with self.assertRaises(Error):
                reader['write_seen'](path,{'../escape'})


if __name__ == '__main__':
    unittest.main()

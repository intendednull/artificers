#!/usr/bin/env python3
"""Summarize powder Simulations downloads. Run from the measurement branch root."""
import json
import sys
from collections import Counter, defaultdict
from statistics import mean, median
from pathlib import Path

entries = json.loads(Path('playtests/league/sonnet-s1/round-4-entries.json').read_text())
books = {e['name']:e['spells'] for e in entries}


def category(text):
    if 'Gunpowder' in text:
        return 'GP+Lava' if 'Lava' in text else 'GP+Acid' if 'Acid' in text else 'GP'
    return 'Lava' if ('Lava' in text or 'volcano' in text) else 'other'


def read(file):
    data = defaultdict(list)
    for line in Path(file).read_text().splitlines():
        if line.startswith('== ') and 'exit 0,' not in line:
            raise ValueError(line)
        if line.startswith('league,'):
            print(line)
        if line.startswith('powder '):
            _, d, group = line.split()
        if line.startswith('{'):
            row = json.loads(line)
            name = row.get('panel','table' if 'seats' in row else 'range')
            data[name,int(d)].append(row)
    assert data
    return data


def shots(d, rows):
    by_price = defaultdict(list)
    for r in sorted(rows,key=lambda r:r['recipe']):
        text,price = r['recipe'],r['points']
        targets = [r['close']]+r['far']
        hp = [s['damage_that_turn'] for s in targets]
        types = Counter()
        for s in targets:
            for kind, cause, tick, amount in s['first_hits']:
                types[(kind,'tick' if tick else 'direct')] += amount
        print(d, price, text, hp, round(mean(hp)/price,3),
              [s['own_health_lost'] for s in targets],
              {k:round(v/3,1) for k,v in types.items()})
        if 7<=price<=11 and 'on_impact' not in text:
            by_price['gp' if 'Gunpowder' in text else 'other'].append((mean(hp)/price,text))
    for k,values in by_price.items():
        print('best',d,k,sorted(values,reverse=True)[:3])


def matches(panel,d,rows):
    decided = [r for r in rows if r['winner'] is not None]
    opener = sum(r['winner']==r['turn_log'][0][1] for r in decided)
    turns = [r['turns'] for r in rows]
    if panel in ('table','league'):
        sole='Floor Is Optional'
        starts=[r for r in rows if sole in r['seats']]
        wins=[r for r in starts if r['winner'] is not None and r['seats'][r['winner']]==sole]
        print('powder-free wins',len(wins),len(starts))
        if panel=='table':
            print('powder-free score',mean(r['score'][r['seats'].index(sole)] for r in starts))
        else:
            last,credited,causal,winning=Counter(),Counter(),Counter(),Counter()
            for r in rows:
                for f in r['falls']:
                    i=1-f['seat']
                    slots=[a[3] for a in r['turn_log'] if a[0]<=f['turn'] and a[1]==i and a[2]=='shot' and a[3]]
                    if not slots: continue
                    kind=category(books[r['seats'][i]][slots[-1]-1])
                    last[kind]+=1
                    if f['last_hit_by']=='rival':
                        credited[kind]+=1
                    if f['caused_by']=='rival_spell':
                        causal[kind]+=1
                if r['winner'] is not None:
                    i=r['winner']
                    slots=[a[3] for a in r['turn_log'] if a[1]==i and a[2]=='shot' and a[3]]
                    if slots: winning[category(books[r['seats'][i]][slots[0]-1])]+=1
            print('last shot',last,'credited',credited,'causal',causal,'winning first shots',winning)
    print(panel,d,len(rows),'decided',len(decided),'opener',opener,
          round(100*opener/len(decided),2),'median',median(turns),'denied',sum(r['denied'] for r in rows))
    if panel!='table':
        print('t1',turns.count(1),'by2',sum(n<=2 for n in turns),
              'loser never cast',sum(not sum(r['casts'][1-r['winner']]) for r in decided))
        if panel in ('burst','pool'):
            wins = sum(r['seats'][r['winner']]=='Mix' for r in decided)
            print('mixed',wins, round(100*wins/len(decided),2))
        if panel=='league':
            early = [r for r in rows if r['turns']==1]
            def first(r):
                _,seat,_,slot,*_ = r['turn_log'][0]
                return category(books[r['seats'][seat]][slot-1]) if slot else 'none'
            print('t1 category',Counter(map(first,early)), 'hits',sum((Counter(r['damage_by_type']) for r in early),Counter()))
            print('t1 causes',Counter(f['last_cause'] for r in early for f in r['falls']))
        return
    fall = [min([f['turn'] for f in r['falls']]+[9999]) for r in rows]
    print('first out',fall.count(1),'by4',sum(x<=4 for x in fall),'never acted',sum(4-len(r['order']) for r in rows))
    casts,hp,kos,causes,kinds = (Counter() for _ in range(5))
    for r in rows:
        for i,name in enumerate(r['seats']):
            kinds.update(r['dealt_by_type'][i])
            for j,text in enumerate(books[name]):
                if next(e for e in entries if e['name']==name).get('jobs',{}).get(str(j+1),{}).get('job','shot')!='shot': continue
                tag = category(text)
                casts[tag]+=r['casts'][i][j]
                hp[tag]+=r['damage'][i][j]
        for f in r['falls']:
            i=f['by']
            if i is None or i==f['seat']:
                continue
            tag=category(books[r['seats'][i]][f['shortcut']-1]) if f['shortcut'] else 'unknown'
            kos[tag]+=1
            causes[f['cause']]+=1
    print('KO',kos,'all',sum(kos.values()),'GP',sum(n for k,n in kos.items() if k.startswith('GP')),causes.most_common(6))
    print('damage per cast', {k:(n,round(hp[k]/n,2)) for k,n in casts.items() if n},kinds)


for file in sys.argv[1:]:
    ref = {}
    for (panel,d),rows in sorted(read(file).items(), reverse=True):
        keys = [r['recipe'] if panel=='range' else (r['seed'], r['map'],tuple(r['seats'])) for r in rows]
        assert len(keys)==len(set(keys))==dict(range=60,league=90,table=180).get(panel,360), (panel,d,len(keys))
        assert ref.setdefault(panel,set(keys))==set(keys)
        if panel=='range':
            shots(d,rows)
        else:
            matches(panel,d,rows)

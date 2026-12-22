import random

kind2 = 0  # lasts for the whole match


def plan_1():  # Scout
    global kind2
    print(enemy_ahead())
    print(ahead('drop'))
    print(ahead('wall'))
    print(can_move_toward('goal'))
    print(can_move_toward('enemy'))
    print(can_move_toward('enemy0'))
    print(can_move_toward('enemy1'))
    print(can_move_toward('enemy2'))
    print(can_move_toward('checkpoint'))
    print(can_move_toward('scrap'))
    print(can_move_toward('repair'))
    print(have_card('move1'))
    print(game['mode'] == 'rally')
    print(me['kind'] == 2)
    print(distance('goal'))
    print(distance('enemy'))
    print(distance('enemy0'))
    print(distance('enemy1'))
    print(distance('enemy2'))
    print(distance('checkpoint'))
    print(distance('scrap'))
    print(distance('repair'))
    print(number('health'))
    print(number('energy'))
    print(number('slots'))
    print(number('turn'))
    print(number('turns_left'))
    print(number('our_score'))
    print(number('their_score'))
    print(enemy_number('enemy', 'health'))
    print(enemy_number('enemy', 'destroyed'))
    print(enemy_used('enemy', 'guard'))
    print(enemy_just_used('enemy', 'blast'))
    print(enemy_moved('enemy'))
    print(enemy_alive('enemy'))
    print(enemy_number('enemy0', 'health'))
    print(enemy_number('enemy0', 'destroyed'))
    print(enemy_used('enemy0', 'guard'))
    print(enemy_just_used('enemy0', 'blast'))
    print(enemy_moved('enemy0'))
    print(enemy_alive('enemy0'))
    print(enemy_number('enemy1', 'health'))
    print(enemy_number('enemy1', 'destroyed'))
    print(enemy_used('enemy1', 'guard'))
    print(enemy_just_used('enemy1', 'blast'))
    print(enemy_moved('enemy1'))
    print(enemy_alive('enemy1'))
    print(enemy_number('enemy2', 'health'))
    print(enemy_number('enemy2', 'destroyed'))
    print(enemy_used('enemy2', 'guard'))
    print(enemy_just_used('enemy2', 'blast'))
    print(enemy_moved('enemy2'))
    print(enemy_alive('enemy2'))
    print(1 + 2)
    print(random.randint(1, 6))
    print(kind2)
    print(not enemy_ahead())
    kind2 += 1
    use('dash')
    wait()
    play('move1')


def plan_2():  # Trooper
    global kind2
    use('burst')
    move_away('enemy')
    move_away('enemy0')
    move_away('enemy1')
    move_away('enemy2')
    move_away('checkpoint')
    move_away('scrap')
    move_away('repair')
    turn_to('enemy')
    use('brace')


def plan_3():  # Heavy
    global kind2
    use('lob', 'enemy2')
    use('lob')
    for count in range(3):
        move_toward('goal')
        move_toward('enemy')
        move_toward('enemy0')
        move_toward('enemy1')
        move_toward('enemy2')
        move_toward('checkpoint')
        move_toward('scrap')
        move_toward('repair')
    for _ in range(20):
        if full():
            break
        use('guard')


def think(new_game):
    start(new_game)
    orders = []
    for kind in range(3):  # Scout, Trooper, Heavy
        if choose(kind):
            if kind == 0:
                plan_1()
            if kind == 1:
                plan_2()
            if kind == 2:
                plan_3()
        orders.append(me['tape'])
    return orders


# --- What the blocks above are made of ---

DIRS = [(0, -1), (1, 0), (0, 1), (-1, 0)]  # north, east, south, west
# steps, which way relative to facing, quarter turns clockwise
MOVES = {
    'uturn': (0, 0, 2), 'left': (0, 0, 3), 'right': (0, 0, 1), 'back': (-1, 0, 0), 'slidel': (1, 3, 0),
    'slider': (1, 1, 0), 'move1': (1, 0, 0), 'move2': (2, 0, 0), 'move3': (3, 0, 0),
}
BELTS = '^>v<'
SPECIAL = {'dash': 0, 'burst': 1, 'lob': 2}
FAR = 99
game = {}
me = {}  # the robot being programmed, where its program so far should leave it
used = set()
maps = {}
seen = {}  # what each enemy has done so far, by robot id


def start(new_game):
    global game, used, maps
    game, used, maps = new_game, set(), {}
    watch()


def watch():
    last = game['last']  # None on turn 1
    for r in game['state']['robots']:
        if r['seat'] == game['you']:
            continue
        s = seen.setdefault(r['id'], {'used': {}, 'just_used': [], 'path': [], 'destroyed': 0})
        s['path'].append((r['x'], r['y']))
        if last:
            slots = last['orders'][r['seat']][r['kind']]
            s['just_used'] = [slot['a'] for slot in slots if slot and 'a' in slot]
            for action in s['just_used']:
                s['used'][action] = s['used'].get(action, 0) + 1
            s['destroyed'] += len([e for e in last['events'] if e['t'] == 'die' and e['id'] == r['id']])


def enemies(who):
    """Every enemy, or with a number on the end only that kind: enemy0 is a Scout."""
    return [r for r in game['state']['robots'] if r['seat'] != game['you'] and who in ('enemy', 'enemy' + str(r['kind']))]


def find(who):
    """The nearest of them, and only one that's out of the match if all of them are."""
    x, y, _ = me['at']
    return min(enemies(who), key=lambda r: (not r['alive'], abs(r['x'] - x) + abs(r['y'] - y)))


def enemy_alive(who):
    return find(who)['alive']


def enemy_moved(who):
    path = seen[find(who)['id']]['path']
    return len(path) > 1 and path[-1] != path[-2]


def enemy_just_used(who, action):
    return action in seen[find(who)['id']]['just_used']


def enemy_used(who, action):
    return seen[find(who)['id']]['used'].get(action, 0)


def enemy_number(who, what):
    robot = find(who)
    if what == 'health':
        return robot['hp'] if robot['alive'] else 0
    return seen[robot['id']]['destroyed']


def choose(kind):
    """Starts on a robot's program. False if it's out of the match."""
    global me
    robot = game['state']['robots'][game['you'] * 3 + kind]
    me = {'id': robot['id'], 'kind': kind, 'health': robot['hp'], 'at': (robot['x'], robot['y'], robot['dir']), 'energy': 4, 'tape': []}
    return robot['alive']


def tile(x, y):
    return game['board'][y][x] if 0 <= x < 15 and 0 <= y < 11 else 'O'  # off the board is a drop


def solid(x, y):
    return tile(x, y) in '#nesw' or any(square == y * 15 + x for square, _ in game['state']['crates'])


def full():
    return len(me['tape']) >= 5


def targets(thing):
    state = game['state']
    if thing == 'goal':
        thing = {'rally': 'checkpoint', 'salvage': 'scrap', 'survival': 'enemy'}[game['mode']]
    if thing == 'scrap':
        return [(square % 15, square // 15) for square in state['salvage']]
    if thing.startswith('enemy'):
        return [(r['x'], r['y']) for r in enemies(thing) if r['alive']]
    sign = '+' if thing == 'repair' else str(1 + state['score'][game['you']] % 3)
    return [(x, y) for y in range(11) for x in range(15) if tile(x, y) == sign]


def steps_to(thing):
    """How many steps every square is from the nearest one, round walls and pits."""
    if thing not in maps:
        edge = targets(thing)
        steps = {spot: 0 for spot in edge}
        while edge:
            after = []
            for x, y in edge:
                for dx, dy in DIRS:
                    spot = (x + dx, y + dy)
                    if spot not in steps and tile(spot[0], spot[1]) != 'O' and not solid(spot[0], spot[1]):
                        steps[spot] = steps[(x, y)] + 1
                        after.append(spot)
            edge = after
        maps[thing] = steps
    return maps[thing]


def distance(thing):
    return steps_to(thing).get(me['at'][:2], FAR)


def walk(at, move):
    """Where a card takes a robot if nobody is in the way, belts included. None if it falls."""
    x, y, facing = at
    steps, side, turn = move
    facing = (facing + turn) % 4
    dx, dy = DIRS[(facing + side + (2 if steps < 0 else 0)) % 4]
    for _ in range(abs(steps)):
        if solid(x + dx, y + dy):
            break
        x, y = x + dx, y + dy
        if tile(x, y) == 'O':
            return None
    if tile(x, y) in BELTS:
        dx, dy = DIRS[BELTS.index(tile(x, y))]
        if not solid(x + dx, y + dy):
            x, y = x + dx, y + dy
    return None if tile(x, y) == 'O' else (x, y, facing)


def turns_to(thing, at):
    """Quarter turns before the way there is straight ahead."""
    steps = steps_to(thing)
    here = steps.get(at[:2], FAR)
    best = 3
    for turn, cost in ((0, 0), (1, 1), (3, 1), (2, 2)):
        dx, dy = DIRS[(at[2] + turn) % 4]
        if steps.get((at[0] + dx, at[1] + dy), FAR) < here:
            best = min(best, cost)
    return 0 if here == 0 else best


def bearing(thing, at):
    """Quarter turns before the nearest one is more or less in front."""
    x, y, facing = at
    spots = targets(thing)
    if not spots:
        return 0
    gx, gy = min(spots, key=lambda s: abs(s[0] - x) + abs(s[1] - y))
    ahead = (gx - x) * DIRS[facing][0] + (gy - y) * DIRS[facing][1]
    side = abs((gx - x) * DIRS[facing][1]) + abs((gy - y) * DIRS[facing][0])
    return 0 if ahead >= side else 1 if side >= -ahead else 2


def cards():
    return [(i, card['name']) for i, card in enumerate(game['hand']) if i not in used]


def best_card(cost, names=None):
    """The card that lowers the cost most without falling, or None if none does."""
    best, least = None, cost(me['at'])
    for i, name in cards():
        end = walk(me['at'], MOVES[name]) if names is None or name in names else None
        if end and cost(end) < least:
            best, least = i, cost(end)
    return best


def toward(thing):
    return best_card(lambda at: steps_to(thing).get(at[:2], FAR) * 3 + turns_to(thing, at))


def put(i):
    if i is None or full():
        return
    used.add(i)
    me['tape'].append({'c': i})
    me['at'] = walk(me['at'], MOVES[game['hand'][i]['name']]) or me['at']


def move_toward(thing):
    put(toward(thing))


def can_move_toward(thing):
    return not full() and toward(thing) is not None


def move_away(thing):
    put(best_card(lambda at: -steps_to(thing).get(at[:2], -FAR)))


def turn_to(thing):
    put(best_card(lambda at: bearing(thing, at), ('left', 'right', 'uturn')))


def have_card(name):
    return any(n == name for _, n in cards())


def play(name):
    found = [i for i, n in cards() if n == name]
    put(found[0] if found else None)


def use(action, who='enemy'):
    cost = 2 if action in ('burst', 'lob') else 1
    if full() or me['energy'] < cost or SPECIAL.get(action, me['kind']) != me['kind']:
        return
    slot = {'a': action}
    if action == 'lob':
        x, y, _ = me['at']
        near = [(abs(ex - x) + abs(ey - y), ex, ey) for ex, ey in targets(who)]
        if not near or min(near)[0] > 6:
            return
        _, slot['x'], slot['y'] = min(near)
    if action == 'dash':
        me['at'] = walk(me['at'], MOVES['move1']) or me['at']
    me['energy'] -= cost
    me['tape'].append(slot)


def wait():
    if not full():
        me['tape'].append(None)


def enemy_ahead():
    """Whether a shot straight ahead would hit an enemy, if everyone stayed where they are."""
    x, y, facing = me['at']
    dx, dy = DIRS[facing]
    seats = {(r['x'], r['y']): r['seat'] for r in game['state']['robots'] if r['alive'] and r['id'] != me['id']}
    for _ in range(8):
        x, y = x + dx, y + dy
        if (x, y) in seats:
            return seats[(x, y)] != game['you']
        if solid(x, y) or not (0 <= x < 15 and 0 <= y < 11):
            return False
    return False


def ahead(what):
    x, y, facing = me['at']
    x, y = x + DIRS[facing][0], y + DIRS[facing][1]
    return solid(x, y) if what == 'wall' else tile(x, y) == 'O'


def number(what):
    you, state = game['you'], game['state']
    if what == 'health':
        return me['health']
    if what == 'energy':
        return me['energy']
    if what == 'slots':
        return 5 - len(me['tape'])
    if what == 'turn':
        return game['turn']
    if what == 'turns_left':
        return game['turns'] - game['turn']
    return state['score'][you if what == 'our_score' else 1 - you]


# blocks: {"blocks":{"languageVersion":0,"blocks":[{"type":"bot_plan","id":"b125","x":20,"y":0,"fields":{"WHO":"0"},"inputs":{"DO":{"block":{"type":"bot_say","id":"b124","inputs":{"WHAT":{"block":{"type":"bot_enemy_ahead","id":"b1"}}},"next":{"block":{"type":"bot_say","id":"b123","inputs":{"WHAT":{"block":{"type":"bot_ahead","id":"b2","fields":{"WHAT":"drop"}}}},"next":{"block":{"type":"bot_say","id":"b122","inputs":{"WHAT":{"block":{"type":"bot_ahead","id":"b3","fields":{"WHAT":"wall"}}}},"next":{"block":{"type":"bot_say","id":"b121","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b4","fields":{"PLACE":"goal"}}}},"next":{"block":{"type":"bot_say","id":"b120","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b5","fields":{"PLACE":"enemy"}}}},"next":{"block":{"type":"bot_say","id":"b119","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b6","fields":{"PLACE":"enemy0"}}}},"next":{"block":{"type":"bot_say","id":"b118","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b7","fields":{"PLACE":"enemy1"}}}},"next":{"block":{"type":"bot_say","id":"b117","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b8","fields":{"PLACE":"enemy2"}}}},"next":{"block":{"type":"bot_say","id":"b116","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b9","fields":{"PLACE":"checkpoint"}}}},"next":{"block":{"type":"bot_say","id":"b115","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b10","fields":{"PLACE":"scrap"}}}},"next":{"block":{"type":"bot_say","id":"b114","inputs":{"WHAT":{"block":{"type":"bot_can","id":"b11","fields":{"PLACE":"repair"}}}},"next":{"block":{"type":"bot_say","id":"b113","inputs":{"WHAT":{"block":{"type":"bot_have","id":"b12","fields":{"CARD":"move1"}}}},"next":{"block":{"type":"bot_say","id":"b112","inputs":{"WHAT":{"block":{"type":"bot_mode","id":"b13","fields":{"MODE":"rally"}}}},"next":{"block":{"type":"bot_say","id":"b111","inputs":{"WHAT":{"block":{"type":"bot_kind","id":"b14","fields":{"KIND":"2"}}}},"next":{"block":{"type":"bot_say","id":"b110","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b15","fields":{"PLACE":"goal"}}}},"next":{"block":{"type":"bot_say","id":"b109","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b16","fields":{"PLACE":"enemy"}}}},"next":{"block":{"type":"bot_say","id":"b108","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b17","fields":{"PLACE":"enemy0"}}}},"next":{"block":{"type":"bot_say","id":"b107","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b18","fields":{"PLACE":"enemy1"}}}},"next":{"block":{"type":"bot_say","id":"b106","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b19","fields":{"PLACE":"enemy2"}}}},"next":{"block":{"type":"bot_say","id":"b105","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b20","fields":{"PLACE":"checkpoint"}}}},"next":{"block":{"type":"bot_say","id":"b104","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b21","fields":{"PLACE":"scrap"}}}},"next":{"block":{"type":"bot_say","id":"b103","inputs":{"WHAT":{"block":{"type":"bot_distance","id":"b22","fields":{"PLACE":"repair"}}}},"next":{"block":{"type":"bot_say","id":"b102","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b23","fields":{"WHAT":"health"}}}},"next":{"block":{"type":"bot_say","id":"b101","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b24","fields":{"WHAT":"energy"}}}},"next":{"block":{"type":"bot_say","id":"b100","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b25","fields":{"WHAT":"slots"}}}},"next":{"block":{"type":"bot_say","id":"b99","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b26","fields":{"WHAT":"turn"}}}},"next":{"block":{"type":"bot_say","id":"b98","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b27","fields":{"WHAT":"turns_left"}}}},"next":{"block":{"type":"bot_say","id":"b97","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b28","fields":{"WHAT":"our_score"}}}},"next":{"block":{"type":"bot_say","id":"b96","inputs":{"WHAT":{"block":{"type":"bot_number","id":"b29","fields":{"WHAT":"their_score"}}}},"next":{"block":{"type":"bot_say","id":"b95","inputs":{"WHAT":{"block":{"type":"bot_enemy_number","id":"b30","fields":{"WHAT":"health","WHO":"enemy"}}}},"next":{"block":{"type":"bot_say","id":"b94","inputs":{"WHAT":{"block":{"type":"bot_enemy_number","id":"b31","fields":{"WHAT":"destroyed","WHO":"enemy"}}}},"next":{"block":{"type":"bot_say","id":"b93","inputs":{"WHAT":{"block":{"type":"bot_enemy_used","id":"b32","fields":{"WHO":"enemy","ACTION":"guard"}}}},"next":{"block":{"type":"bot_say","id":"b92","inputs":{"WHAT":{"block":{"type":"bot_enemy_just_used","id":"b33","fields":{"WHO":"enemy","ACTION":"blast"}}}},"next":{"block":{"type":"bot_say","id":"b91","inputs":{"WHAT":{"block":{"type":"bot_enemy_moved","id":"b34","fields":{"WHO":"enemy"}}}},"next":{"block":{"type":"bot_say","id":"b90","inputs":{"WHAT":{"block":{"type":"bot_enemy_alive","id":"b35","fields":{"WHO":"enemy"}}}},"next":{"block":{"type":"bot_say","id":"b89","inputs":{"WHAT":{"block":{"type":"bot_enemy_number","id":"b36","fields":{"WHAT":"health","WHO":"enemy0"}}}},"next":{"block":{"type":"bot_say","id":"b88","inputs":{"WHAT":{"block":{"type":"bot_enemy_number","id":"b37","fields":{"WHAT":"destroyed","WHO":"enemy0"}}}},"next":{"block":{"type":"bot_say","id":"b87","inputs":{"WHAT":{"block":{"type":"bot_enemy_used","id":"b38","fields":{"WHO":"enemy0","ACTION":"guard"}}}},"next":{"block":{"type":"bot_say","id":"b86","inputs":{"WHAT":{"block":{"type":"bot_enemy_just_used","id":"b39","fields":{"WHO":"enemy0","ACTION":"blast"}}}},"next":{"block":{"type":"bot_say","id":"b85","inputs":{"WHAT":{"block":{"type":"bot_enemy_moved","id":"b40","fields":{"WHO":"enemy0"}}}},"next":{"block":{"type":"bot_say","id":"b84","inputs":{"WHAT":{"block":{"type":"bot_enemy_alive","id":"b41","fields":{"WHO":"enemy0"}}}},"next":{"block":{"type":"bot_say","id":"b83","inputs":{"WHAT":{"block":{"type":"bot_enemy_number","id":"b42","fields":{"WHAT":"health","WHO":"enemy1"}}}},"next":{"block":{"type":"bot_say","id":"b82","inputs":{"WHAT":{"block":{"type":"bot_enemy_number","id":"b43","fields":{"WHAT":"destroyed","WHO":"enemy1"}}}},"next":{"block":{"type":"bot_say","id":"b81","inputs":{"WHAT":{"block":{"type":"bot_enemy_used","id":"b44","fields":{"WHO":"enemy1","ACTION":"guard"}}}},"next":{"block":{"type":"bot_say","id":"b80","inputs":{"WHAT":{"block":{"type":"bot_enemy_just_used","id":"b45","fields":{"WHO":"enemy1","ACTION":"blast"}}}},"next":{"block":{"type":"bot_say","id":"b79","inputs":{"WHAT":{"block":{"type":"bot_enemy_moved","id":"b46","fields":{"WHO":"enemy1"}}}},"next":{"block":{"type":"bot_say","id":"b78","inputs":{"WHAT":{"block":{"type":"bot_enemy_alive","id":"b47","fields":{"WHO":"enemy1"}}}},"next":{"block":{"type":"bot_say","id":"b77","inputs":{"WHAT":{"block":{"type":"bot_enemy_number","id":"b48","fields":{"WHAT":"health","WHO":"enemy2"}}}},"next":{"block":{"type":"bot_say","id":"b76","inputs":{"WHAT":{"block":{"type":"bot_enemy_number","id":"b49","fields":{"WHAT":"destroyed","WHO":"enemy2"}}}},"next":{"block":{"type":"bot_say","id":"b75","inputs":{"WHAT":{"block":{"type":"bot_enemy_used","id":"b50","fields":{"WHO":"enemy2","ACTION":"guard"}}}},"next":{"block":{"type":"bot_say","id":"b74","inputs":{"WHAT":{"block":{"type":"bot_enemy_just_used","id":"b51","fields":{"WHO":"enemy2","ACTION":"blast"}}}},"next":{"block":{"type":"bot_say","id":"b73","inputs":{"WHAT":{"block":{"type":"bot_enemy_moved","id":"b52","fields":{"WHO":"enemy2"}}}},"next":{"block":{"type":"bot_say","id":"b72","inputs":{"WHAT":{"block":{"type":"bot_enemy_alive","id":"b53","fields":{"WHO":"enemy2"}}}},"next":{"block":{"type":"bot_say","id":"b71","inputs":{"WHAT":{"block":{"type":"math_arithmetic","id":"b56","fields":{"OP":"ADD"},"inputs":{"A":{"shadow":{"type":"math_number","id":"b54","fields":{"NUM":1}}},"B":{"shadow":{"type":"math_number","id":"b55","fields":{"NUM":2}}}}}}},"next":{"block":{"type":"bot_say","id":"b70","inputs":{"WHAT":{"block":{"type":"math_random_int","id":"b59","inputs":{"FROM":{"shadow":{"type":"math_number","id":"b57","fields":{"NUM":1}}},"TO":{"shadow":{"type":"math_number","id":"b58","fields":{"NUM":6}}}}}}},"next":{"block":{"type":"bot_say","id":"b69","inputs":{"WHAT":{"block":{"type":"variables_get","id":"b60","fields":{"VAR":{"id":"v1"}}}}},"next":{"block":{"type":"bot_say","id":"b68","inputs":{"WHAT":{"block":{"type":"logic_negate","id":"b62","inputs":{"BOOL":{"block":{"type":"bot_enemy_ahead","id":"b61"}}}}}},"next":{"block":{"type":"math_change","id":"b67","fields":{"VAR":{"id":"v1"}},"inputs":{"DELTA":{"shadow":{"type":"math_number","id":"b63","fields":{"NUM":1}}}},"next":{"block":{"type":"bot_use","id":"b66","fields":{"ACTION":"dash"},"next":{"block":{"type":"bot_wait","id":"b65","next":{"block":{"type":"bot_play","id":"b64","fields":{"CARD":"move1"}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}},{"type":"bot_plan","id":"b136","x":420,"y":0,"fields":{"WHO":"1"},"inputs":{"DO":{"block":{"type":"bot_use","id":"b135","fields":{"ACTION":"burst"},"next":{"block":{"type":"bot_away","id":"b134","fields":{"PLACE":"enemy"},"next":{"block":{"type":"bot_away","id":"b133","fields":{"PLACE":"enemy0"},"next":{"block":{"type":"bot_away","id":"b132","fields":{"PLACE":"enemy1"},"next":{"block":{"type":"bot_away","id":"b131","fields":{"PLACE":"enemy2"},"next":{"block":{"type":"bot_away","id":"b130","fields":{"PLACE":"checkpoint"},"next":{"block":{"type":"bot_away","id":"b129","fields":{"PLACE":"scrap"},"next":{"block":{"type":"bot_away","id":"b128","fields":{"PLACE":"repair"},"next":{"block":{"type":"bot_face","id":"b127","fields":{"PLACE":"enemy"},"next":{"block":{"type":"bot_use","id":"b126","fields":{"ACTION":"brace"}}}}}}}}}}}}}}}}}}}}}}},{"type":"bot_plan","id":"b151","x":420,"y":420,"fields":{"WHO":"2"},"inputs":{"DO":{"block":{"type":"bot_lob","id":"b150","fields":{"WHO":"enemy2"},"next":{"block":{"type":"bot_use","id":"b149","fields":{"ACTION":"lob"},"next":{"block":{"type":"controls_repeat_ext","id":"b148","inputs":{"TIMES":{"shadow":{"type":"math_number","id":"b137","fields":{"NUM":3}}},"DO":{"block":{"type":"bot_toward","id":"b145","fields":{"PLACE":"goal"},"next":{"block":{"type":"bot_toward","id":"b144","fields":{"PLACE":"enemy"},"next":{"block":{"type":"bot_toward","id":"b143","fields":{"PLACE":"enemy0"},"next":{"block":{"type":"bot_toward","id":"b142","fields":{"PLACE":"enemy1"},"next":{"block":{"type":"bot_toward","id":"b141","fields":{"PLACE":"enemy2"},"next":{"block":{"type":"bot_toward","id":"b140","fields":{"PLACE":"checkpoint"},"next":{"block":{"type":"bot_toward","id":"b139","fields":{"PLACE":"scrap"},"next":{"block":{"type":"bot_toward","id":"b138","fields":{"PLACE":"repair"}}}}}}}}}}}}}}}}}},"next":{"block":{"type":"bot_fill","id":"b147","inputs":{"DO":{"block":{"type":"bot_use","id":"b146","fields":{"ACTION":"guard"}}}}}}}}}}}}}},{"type":"bot_wait","id":"b152","x":800,"y":0}]},"variables":[{"name":"kind","id":"v1"}]}

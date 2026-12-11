def add(a, b):
    return a + b


def fact(n):
    if n <= 1:
        return 1
    return n * fact(n - 1)


def run():
    n = int(input("n = "))
    print("sum", add(n, 5))
    print("fact", fact(n))
    return 0


if __name__ == "__main__":
    run()

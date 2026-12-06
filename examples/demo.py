def run():
    name = input("name = ")
    n = int(input("n = "))
    rate = float(input("rate = "))
    total = 0.0
    k = 0
    while k < 5:
        if k % 2 == 0:
            total = total + k * rate * n
        else:
            total = total - k * rate * n
        k = k + 1
    print("hello", name)
    print("total =", total)
    return total


if __name__ == "__main__":
    run()
